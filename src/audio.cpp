#include "audio.hpp"
#include "pcm_ring.hpp"
#include "pcm_seam.hpp"
#include "timeline.hpp"
#include <cmath>
// MF headers must precede KS/WASAPI on MinGW 13.1.
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <audioclient.h>
#include <avrt.h>
#include <ksmedia.h>
#include <mmdeviceapi.h>
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cstring>
#include <optional>
#include <thread>

namespace lf {
namespace {
struct Mf {
    Mf() { check(MFStartup(MF_VERSION,MFSTARTUP_LITE),L"Media Foundation startup"); }
    ~Mf() { MFShutdown(); }
};
struct CoFree { void operator()(void* p) const noexcept { CoTaskMemFree(p); } };
struct AudioPriority {
    DWORD index{};
    HANDLE token=AvSetMmThreadCharacteristicsW(L"Audio",&index);
    ~AudioPriority() { if (token) AvRevertMmThreadCharacteristics(token); }
};
struct ReleaseBuffer {
    IMFMediaBuffer* buffer;
    ~ReleaseBuffer() { buffer->Unlock(); }
};

std::uint64_t performance_counter() noexcept {
    LARGE_INTEGER value{};
    return QueryPerformanceCounter(&value) && value.QuadPart>0 ?
        static_cast<std::uint64_t>(value.QuadPart) : 0;
}

PcmFormat layout(const WAVEFORMATEX& wave,UINT32 size) noexcept {
    PcmFormat p{PcmKind::unknown,wave.nSamplesPerSec,wave.nChannels,wave.wBitsPerSample,
                wave.wBitsPerSample,wave.nBlockAlign,0};
    if (wave.wFormatTag==WAVE_FORMAT_PCM) p.kind=PcmKind::pcm;
    if (wave.wFormatTag==WAVE_FORMAT_EXTENSIBLE && size>=sizeof(WAVEFORMATEXTENSIBLE) &&
        wave.cbSize>=sizeof(WAVEFORMATEXTENSIBLE)-sizeof(WAVEFORMATEX)) {
        const auto& ext=reinterpret_cast<const WAVEFORMATEXTENSIBLE&>(wave);
        if (IsEqualGUID(ext.SubFormat,MFAudioFormat_PCM)) {
            p.kind=PcmKind::extensible_pcm;
            p.speaker_mask=ext.dwChannelMask;
            p.valid_bits=ext.Samples.wValidBitsPerSample;
        }
    }
    return p;
}


// The render thread owns this stream and all of its COM interfaces. A track
// supplies PCM; it is not responsible for the lifetime of the endpoint.
struct WasapiStream {
    Event ready=event();
    ComPtr<IAudioClient> client;
    ComPtr<IAudioRenderClient> render_client;
    ComPtr<IAudioStreamVolume> gain;
    UINT32 capacity{},channels{};
    float last_volume=-1;
    bool running=false;
    std::optional<AudioPriority> priority;

    explicit WasapiStream(const WAVEFORMATEX& wave) {
        ComPtr<IMMDeviceEnumerator> enumeration;
        check(CoCreateInstance(__uuidof(MMDeviceEnumerator),nullptr,CLSCTX_INPROC_SERVER,
              IID_PPV_ARGS(enumeration.GetAddressOf())),L"Enumerate WASAPI devices");
        ComPtr<IMMDevice> endpoint;
        check(enumeration->GetDefaultAudioEndpoint(eRender,eMultimedia,endpoint.GetAddressOf()),
              L"Find default audio output");
        check(endpoint->Activate(__uuidof(IAudioClient),CLSCTX_ALL,nullptr,
              reinterpret_cast<void**>(client.GetAddressOf())),L"Activate audio endpoint");
        constexpr DWORD flags=AUDCLNT_STREAMFLAGS_EVENTCALLBACK|0x80000000u|0x08000000u;
        // AUTOCONVERTPCM and SRC_DEFAULT_QUALITY are missing in some older
        // MinGW headers; their documented Win32 values are used above.
        check(client->Initialize(AUDCLNT_SHAREMODE_SHARED,flags,0,0,&wave,nullptr),
              L"Initialize WASAPI shared PCM");
        check(client->SetEventHandle(ready.get()),L"Set WASAPI wake event");
        check(client->GetBufferSize(&capacity),L"Get device buffer size");
        check(client->GetService(IID_PPV_ARGS(render_client.GetAddressOf())),L"Get WASAPI renderer");
        check(client->GetService(IID_PPV_ARGS(gain.GetAddressOf())),L"Get stream volume");
        check(gain->GetChannelCount(&channels),L"Get volume channels");
        if (!channels || channels>16) throw WinError{E_INVALIDARG,L"Volume channel count"};
        priority.emplace();
    }
    ~WasapiStream() { if (running) client->Stop(); }
    WasapiStream(const WasapiStream&)=delete;
    void volume(float value) {
        if (last_volume==value) return;
        std::array<float,16> values;
        values.fill(value);
        check(gain->SetAllVolumes(channels,values.data()),L"Set stream volume");
        last_volume=value;
    }
    void start() {
        check(client->Start(),L"Start audio output");
        running=true;
    }
    void pause() {
        check(client->Stop(),L"Pause audio");
        running=false;
    }
};

constexpr DWORD format_stream=static_cast<DWORD>(MF_SOURCE_READER_FIRST_AUDIO_STREAM);
constexpr DWORD all_streams=static_cast<DWORD>(MF_SOURCE_READER_ALL_STREAMS);
constexpr DWORD media_source=static_cast<DWORD>(MF_SOURCE_READER_MEDIASOURCE);
}

struct Audio::Session {
    Event quit=event(true), command=event(), writable=event(), activation=event(true), ready=event(true);
    std::atomic<Playback> state{Playback::opening};
    std::atomic<bool> halted, eof{false}, seekable{false}, prefill_ready{false};
    std::atomic<std::uint64_t> duration_ticks{0}, origin{0};
    const std::filesystem::path file;
    const std::int64_t target;
    const bool staged, collect_timing;
    PcmFormat pcm;
    std::atomic<bool> has_pcm{false};
    std::atomic<std::uint64_t> first_submit{0}, drained_at{0}, endpoint_start{0};
    std::atomic<float> wanted_volume;
    std::atomic<unsigned> rate{0}, channel_count{0}, bit_depth{0};
    std::atomic<std::uint64_t> submitted{0}, duration{0}, missing{0}, decoded{0}, rendered{0};
    std::atomic_flag failure_claimed{};
    std::atomic<HRESULT> failure{S_OK};
    std::atomic<const wchar_t*> operation{nullptr};
    // The decoder owns production; Audio keeps the session alive until
    // the output worker has stopped consuming these buffers.
    std::unique_ptr<WAVEFORMATEX,CoFree> wave_storage;
    std::unique_ptr<PcmRing> pcm_storage;
    std::jthread decoder;

    explicit Session(std::filesystem::path path,float gain,std::int64_t start=0,
                     bool paused=false,bool prepare_only=false,bool timing=false)
        :halted(paused),file(std::move(path)),target(start),staged(prepare_only),collect_timing(timing),
         wanted_volume(gain) {
        decoder=std::jthread([this] {
            try { decode(file); }
            catch (const WinError& e) {
                if (!cancelled()) fail(e);
                SetEvent(quit.get());
            } catch (...) {
                if (!cancelled()) fail({E_FAIL,L"Decoder exception"});
                SetEvent(quit.get());
            }
        });
    }
    ~Session() { SetEvent(quit.get()); }
    bool cancelled() const noexcept { return WaitForSingleObject(quit.get(),0)==WAIT_OBJECT_0; }
    void fail(WinError e) noexcept {
        if (failure_claimed.test_and_set(std::memory_order_relaxed)) return;
        operation.store(e.operation,std::memory_order_relaxed);
        failure.store(e.code,std::memory_order_release);
    }

    void decode(const std::filesystem::path& file) {
        Apartment co(COINIT_MULTITHREADED);
        Mf foundation;
        ComPtr<IMFSourceReader> reader;
        check(MFCreateSourceReaderFromURL(file.c_str(),nullptr,reader.GetAddressOf()),L"Open local audio");
        check(reader->SetStreamSelection(all_streams,FALSE),L"Disable non-audio streams");
        check(reader->SetStreamSelection(format_stream,TRUE),L"Select first audio stream");
        ComPtr<IMFMediaType> type;
        check(MFCreateMediaType(type.GetAddressOf()),L"Create PCM media type");
        check(type->SetGUID(MF_MT_MAJOR_TYPE,MFMediaType_Audio),L"PCM major type");
        check(type->SetGUID(MF_MT_SUBTYPE,MFAudioFormat_PCM),L"PCM subtype");
        check(reader->SetCurrentMediaType(format_stream,nullptr,type.Get()),L"Negotiate decoded PCM");
        type.Reset();
        check(reader->GetCurrentMediaType(format_stream,type.GetAddressOf()),L"Read decoded PCM format");
        WAVEFORMATEX* wave=nullptr;
        UINT32 size=0;
        check(MFCreateWaveFormatExFromMFMediaType(type.Get(),&wave,&size,MFWaveFormatExConvertFlag_Normal),
              L"Convert decoded format for WASAPI");
        wave_storage.reset(wave);
        if (!wave || size<sizeof(WAVEFORMATEX) || size-sizeof(WAVEFORMATEX)<wave->cbSize ||
            !wave->nSamplesPerSec || wave->nSamplesPerSec>768000 || !wave->nChannels || wave->nChannels>16 ||
            (wave->wBitsPerSample!=8 && wave->wBitsPerSample!=16 &&
             wave->wBitsPerSample!=24 && wave->wBitsPerSample!=32) ||
            wave->nBlockAlign!=wave->nChannels*(wave->wBitsPerSample/8))
            throw WinError{E_INVALIDARG,L"Unsupported PCM format"};
        pcm=layout(*wave,size);
        has_pcm.store(true,std::memory_order_release);
        rate.store(wave->nSamplesPerSec);
        channel_count.store(wave->nChannels);
        bit_depth.store(wave->wBitsPerSample);
        PROPVARIANT len{};
        if (SUCCEEDED(reader->GetPresentationAttribute(media_source,MF_PD_DURATION,&len)) &&
            len.vt==VT_UI8) {
            auto time=len.uhVal.QuadPart;
            if (time<=INT64_MAX) {
                duration_ticks.store(time);
                duration.store(time_frames(time,wave->nSamplesPerSec));
            }
        }
        PropVariantClear(&len);
        PROPVARIANT characteristics{};
        if (SUCCEEDED(reader->GetPresentationAttribute(media_source,MF_SOURCE_READER_MEDIASOURCE_CHARACTERISTICS,
                                                       &characteristics)) && characteristics.vt==VT_UI4)
            seekable.store((characteristics.ulVal&MFMEDIASOURCE_CAN_SEEK) && duration.load()>1);
        PropVariantClear(&characteristics);
        if (target>0) {
            PROPVARIANT from{};
            from.vt=VT_I8;
            from.hVal.QuadPart=target;
            check(reader->SetCurrentPosition(GUID_NULL,from),L"Seek in local audio");
            origin.store(time_frames(target,wave->nSamplesPerSec));
        }
        bool preroll=target>0;
        pcm_storage=std::make_unique<PcmRing>(wave->nBlockAlign,32768);
        auto& ring=*pcm_storage;
        HANDLE write_wakes[]{quit.get(),writable.get()};
        auto publish_ready=[&] {
            prefill_ready.store(true,std::memory_order_release);
            SetEvent(ready.get());
        };
        auto wait_activation=[&] {
            if (!staged) return;
            HANDLE waits[]{quit.get(),activation.get()};
            const auto wait=WaitForMultipleObjects(2,waits,FALSE,INFINITE);
            if (wait==WAIT_FAILED) throw WinError{win_error(),L"Await staged audio activation"};
        };
        try {
            while (!cancelled()) {
                DWORD flags=0;
                ComPtr<IMFSample> sample;
                LONGLONG timestamp=0;
                check(reader->ReadSample(format_stream,0,nullptr,&flags,&timestamp,sample.GetAddressOf()),
                      L"Decode local audio");
                if (flags & (MF_SOURCE_READERF_ERROR|MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED))
                    throw WinError{E_FAIL,L"PCM stream changed or failed"};
                if (sample) {
                    ComPtr<IMFMediaBuffer> data;
                    check(sample->ConvertToContiguousBuffer(data.GetAddressOf()),L"Read decoded buffer");
                    BYTE* pointer=nullptr; DWORD bytes=0;
                    check(data->Lock(&pointer,nullptr,&bytes),L"Lock decoded buffer");
                    ReleaseBuffer unlock{data.Get()};
                    if (bytes%wave->nBlockAlign) throw WinError{E_FAIL,L"Truncated PCM frame"};
                    std::span<const std::byte> input(reinterpret_cast<const std::byte*>(pointer),bytes);
                    if (preroll && !input.empty()) {
                        auto drop=trim_to_time(timestamp,target,wave->nSamplesPerSec,bytes/wave->nBlockAlign);
                        input=input.subspan(drop*wave->nBlockAlign);
                        if (!input.empty()) {
                            origin.store(time_frames(static_cast<std::uint64_t>(std::max(timestamp,target)),
                                                     wave->nSamplesPerSec));
                            preroll=false;
                        }
                    }
                    while (!input.empty() && !cancelled()) {
                        auto written=ring.push(input);
                        input=input.subspan(written*wave->nBlockAlign);
                        decoded.fetch_add(written,std::memory_order_relaxed);
                        if (!prefill_ready.load(std::memory_order_relaxed) &&
                            ring.available()>=std::min<DWORD>(8192,wave->nSamplesPerSec/12)) {
                            publish_ready();
                            wait_activation();
                        }
                        // The consumer signals after each successful read. An
                        // auto-reset event retains a signal sent before this wait.
                        if (!written && WaitForMultipleObjects(2,write_wakes,FALSE,INFINITE)==WAIT_FAILED)
                            throw WinError{win_error(),L"Wait for PCM buffer space"};
                    }
                }
                if (flags & MF_SOURCE_READERF_ENDOFSTREAM) {
                    if (!decoded.load(std::memory_order_relaxed)) throw WinError{E_FAIL,L"Media file contains no decoded audio frames"};
                    eof.store(true,std::memory_order_release);
                    if (!prefill_ready.load(std::memory_order_relaxed) && !cancelled()) publish_ready();
                    break;
                }
            }
        } catch (const WinError& e) {
            if (!cancelled()) fail(e);
            SetEvent(quit.get());
        } catch (...) {
            if (!cancelled()) fail({E_FAIL,L"Decode loop exception"});
            SetEvent(quit.get());
        }
        // PCM is copied into session-owned storage; MF can shut down here,
        // including when the renderer is still draining the tail.
    }

};

struct Audio::Output {
    Session& source;
    Session* const successor;
    const HANDLE completion;
    std::jthread worker;

    Output(Session& track,Session* next,HANDLE notify)
        :source(track),successor(next),completion(notify),worker([this] {
        auto* active=&source;
        try {
            const HANDLE waits[]{source.quit.get(),source.ready.get()};
            auto result=WaitForMultipleObjects(2,waits,FALSE,INFINITE);
            if (result==WAIT_FAILED) throw WinError{win_error(),L"Await decoded PCM"};
            if (result==WAIT_OBJECT_0+1 && source.prefill_ready.load(std::memory_order_acquire) &&
                !source.cancelled()) render(active);
        } catch (const WinError& e) {
            if (!source.cancelled() && !active->cancelled()) active->fail(e);
        } catch (...) {
            if (!source.cancelled() && !active->cancelled()) active->fail({E_FAIL,L"WASAPI exception"});
        }
        SetEvent(active->quit.get());
    }) {}
    ~Output() { SetEvent(source.quit.get()); }

    static void submit(Session& track,std::size_t frames) noexcept {
        const auto previous=track.submitted.fetch_add(frames,std::memory_order_relaxed);
        if (track.collect_timing && frames && !previous)
            track.first_submit.store(performance_counter(),std::memory_order_relaxed);
        if (frames) SetEvent(track.writable.get());
    }

    void render(Session*& active) {
        const auto& wave=*source.wave_storage;
        const auto frame=wave.nBlockAlign;
        Apartment co(COINIT_MULTITHREADED);
        WasapiStream stream(wave);
        const auto capacity=stream.capacity;
        bool primed=false;
        while (!source.cancelled() && !active->cancelled()) {
            auto& track=*active;
            auto& ring=*track.pcm_storage;
            stream.volume(track.wanted_volume.load());
            if (track.halted.load()) {
                if (stream.running) stream.pause();
                track.state.store(Playback::paused,std::memory_order_release);
            } else {
                UINT32 padding=0;
                check(stream.client->GetCurrentPadding(&padding),L"Read WASAPI padding");
                if (padding>capacity) throw WinError{E_FAIL,L"WASAPI padding exceeds capacity"};
                const auto sent=track.submitted.load(std::memory_order_relaxed);
                const auto lower=sent-std::min<std::uint64_t>(sent,padding);
                if (lower>track.rendered.load(std::memory_order_relaxed))
                    track.rendered.store(lower,std::memory_order_relaxed);
                const auto done=track.eof.load(std::memory_order_acquire);
                const auto tail=done ? ring.available() : 0;
                if (done && !tail && !padding) {
                    if (track.collect_timing) track.drained_at.store(performance_counter(),std::memory_order_relaxed);
                    track.state.store(Playback::ended,std::memory_order_release);
                    SetEvent(completion);
                    break;
                }
                if (stream.running || !primed) {
                    primed=true;
                    auto frames=capacity-padding;
                    SeamPacket seam{};
                    if (done && tail<frames && stream.running && padding && active==&source &&
                        successor && successor->prefill_ready.load(std::memory_order_acquire) &&
                        !successor->cancelled() && SUCCEEDED(successor->failure.load(std::memory_order_acquire)) &&
                        same_pcm_layout(track.pcm,successor->pcm)) {
                        seam=plan_seam(frames,tail,successor->pcm_storage->available());
                    }
                    if (done) frames=static_cast<UINT32>(seam.next ? seam.first+seam.next :
                        std::min<std::size_t>(frames,tail));
                    if (frames) {
                        BYTE* data=nullptr;
                        check(stream.render_client->GetBuffer(frames,&data),L"Acquire WASAPI buffer");
                        std::span<std::byte> packet{reinterpret_cast<std::byte*>(data),
                                                   static_cast<std::size_t>(frames)*frame};
                        if (seam.next) {
                            auto count=copy_seam(packet,frame,ring,*successor->pcm_storage,seam);
                            if (count.first!=seam.first || count.next!=seam.next) {
                                stream.render_client->ReleaseBuffer(0,0);
                                throw WinError{E_FAIL,L"PCM seam changed after reservation"};
                            }
                            check(stream.render_client->ReleaseBuffer(frames,0),L"Submit WASAPI seam");
                            submit(track,count.first);
                            submit(*successor,count.next);
                            active=successor;
                            SetEvent(successor->activation.get());
                            successor->state.store(Playback::playing,std::memory_order_release);
                            // All of A was submitted, but its samples may
                            // still be queued. Do not publish A as drained.
                            track.state.store(Playback::ended,std::memory_order_release);
                        } else {
                            const auto copied=ring.pop(packet);
                            if (copied && copied<frames)
                                std::memset(data+copied*frame,wave.wBitsPerSample==8 ? 0x80 : 0,
                                            (frames-copied)*frame);
                            check(stream.render_client->ReleaseBuffer(frames,copied ? 0u :
                                  static_cast<DWORD>(AUDCLNT_BUFFERFLAGS_SILENT)),L"Submit WASAPI buffer");
                            submit(track,copied);
                            if (!done) track.missing.fetch_add(frames-copied,std::memory_order_relaxed);
                        }
                    }
                }
                if (!stream.running) {
                    stream.start();
                    if (track.collect_timing && !track.endpoint_start.load(std::memory_order_relaxed))
                        track.endpoint_start.store(performance_counter(),std::memory_order_relaxed);
                    track.state.store(Playback::playing,std::memory_order_release);
                }
            }
            HANDLE wakes[]{source.quit.get(),source.command.get(),stream.ready.get(),active->quit.get()};
            auto result=WaitForMultipleObjects(active==&source ? 3u : 4u,wakes,FALSE,stream.running ? 2500 : INFINITE);
            if (result==WAIT_TIMEOUT) throw WinError{HRESULT_FROM_WIN32(ERROR_TIMEOUT),L"WASAPI wake timeout"};
            if (result==WAIT_FAILED) throw WinError{win_error(),L"WASAPI wait"};
        }
    }
};

Audio::Audio(bool timing):collect_timing_(timing) {}
Audio::~Audio()=default;
void Audio::bind(std::unique_ptr<Session> track) {
    // Start with a valid borrowed track; ownership moves without throwing.
    auto output=std::make_unique<Output>(*track,chained_.get(),completion_.get());
    session_=std::move(track);
    output_=std::move(output);
    SetEvent(session_->activation.get());
}
void Audio::open(std::filesystem::path local) {
    stop();
    bind(std::make_unique<Session>(std::move(local),volume_,0,false,false,collect_timing_));
}
void Audio::open_pair(const std::filesystem::path& first,const std::filesystem::path& next) {
    stop();
    auto a=std::make_unique<Session>(first,volume_,0,false,false,collect_timing_);
    chained_=std::make_unique<Session>(next,volume_,0,false,true,collect_timing_);
    try { bind(std::move(a)); }
    catch (...) { stop(); throw; }
}
void Audio::stop() noexcept {
    output_.reset(); // release the endpoint before joining a blocked decoder
    session_.reset();
    staged_.reset();
    chained_.reset();
}
void Audio::prepare(const std::filesystem::path& local) {
    discard_prepared();
    staged_=std::make_unique<Session>(local,volume_,0,false,true,collect_timing_);
}
void Audio::discard_prepared() noexcept { staged_.reset(); }
bool Audio::prepared(const std::filesystem::path& local) const noexcept {
    return staged_ && staged_->file==local && staged_->prefill_ready.load(std::memory_order_acquire) &&
        SUCCEEDED(staged_->failure.load(std::memory_order_acquire)) && !staged_->cancelled();
}
bool Audio::activate_prepared(const std::filesystem::path& local) {
    if (!prepared(local)) return false;
    output_.reset();
    session_.reset();
    chained_.reset();
    staged_->wanted_volume.store(volume_);
    bind(std::move(staged_));
    return true;
}
bool Audio::seek(double fraction) {
    if (!session_ || !session_->seekable.load() || !std::isfinite(fraction)) return false;
    const auto status_now=status().state;
    if (status_now!=Playback::paused && status_now!=Playback::playing && status_now!=Playback::ended) return false;
    const auto total=session_->duration_ticks.load();
    const auto hz=session_->rate.load();
    const auto safe_end=total-std::min(total,(timebase+hz-1)/hz);
    const auto fraction_clamped=std::clamp(fraction,0.,1.);
    const auto request=fraction_clamped>=1. ? safe_end :
        std::min(safe_end,static_cast<std::uint64_t>(fraction_clamped*static_cast<double>(total)));
    auto file=session_->file;
    const bool paused=status_now==Playback::ended || session_->halted.load();
    stop();  // Retire and join old device/decoder before opening a new PCM ring.
    bind(std::make_unique<Session>(std::move(file),volume_,static_cast<std::int64_t>(request),paused,false,collect_timing_));
    return true;
}
bool Audio::pause_requested() const noexcept {
    return session_ && session_->halted.load();
}
void Audio::toggle_pause() noexcept { set_paused(!pause_requested()); }
void Audio::set_paused(bool pause) noexcept {
    if (!session_) return;
    if (chained_) chained_->halted.store(pause);
    if (session_->halted.exchange(pause)!=pause) SetEvent(session_->command.get());
}
void Audio::set_volume(float volume) noexcept {
    volume_=std::clamp(volume,0.f,1.f);
    if (chained_) chained_->wanted_volume.store(volume_);
    if (session_) {
        session_->wanted_volume.store(volume_);
        SetEvent(session_->command.get());
    }
}
PlaybackStatus Audio::status() const noexcept { return snapshot(session_.get()); }
PlaybackStatus Audio::continuation_status() const noexcept { return snapshot(chained_.get()); }
PlaybackStatus Audio::snapshot(const Session* track) const noexcept {
    if (!track) return {.volume=volume_};
    const auto& s=*track;
    auto state=s.state.load(std::memory_order_acquire);
    auto failure=s.failure.load(std::memory_order_acquire);
    return {FAILED(failure)?Playback::error:state,failure,s.operation.load(std::memory_order_relaxed),
            s.rate.load(),s.submitted.load(),s.duration.load(),s.missing.load(),
            s.decoded.load(),s.rendered.load(),s.channel_count.load(),s.bit_depth.load(),volume_,
            s.origin.load(),s.seekable.load(),s.has_pcm.load(std::memory_order_acquire)?s.pcm:PcmFormat{},
            s.first_submit.load(std::memory_order_relaxed),s.drained_at.load(std::memory_order_relaxed),s.endpoint_start.load(std::memory_order_relaxed)};
}
}
