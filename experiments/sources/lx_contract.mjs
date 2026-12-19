// Synthetic-only contract harness. No network and no arbitrary script loader.
import { AsyncLocalStorage } from 'node:async_hooks'
import { Buffer } from 'node:buffer'

const platforms = new Set(['kw','kg','tx','wy','mg','local'])
const qualities = new Set(['128k','320k','flac','flac24bit'])
const events = Object.freeze({inited:'inited',request:'request'})
const localActions = new Set(['musicUrl','pic','lyric'])

function code(value) { return new Error(value) }
function httpUrl(value) {
  if (typeof value !== 'string' || value.length > 4096) throw code('bad-url')
  let u
  try { u = new URL(value) } catch { throw code('bad-url') }
  if (!['http:','https:'].includes(u.protocol) || u.username || u.password) throw code('bad-url')
  return value // Do not reserialize opaque signed paths/query fields.
}

export function createFixtureHost(register, transport) {
  const scope = new AsyncLocalStorage()
  let sources, handler
  const lx = Object.freeze({
    env:'desktop',
    EVENT_NAMES:events,
    on(event,callback) {
      if (event!==events.request || typeof callback!=='function' || handler || sources) throw code('bad-handler')
      handler=callback
    },
    send(event,data) {
      if (event!==events.inited || !handler || sources || !data?.sources || typeof data.sources!=='object') throw code('bad-init')
      const tmp=new Map()
      for (const [id,v] of Object.entries(data.sources)) {
        if (!platforms.has(id) || v?.type!=='music' || !Array.isArray(v.actions) || !Array.isArray(v.qualitys) ||
            !v.actions.length || !v.actions.every(a=>id==='local'?localActions.has(a):a==='musicUrl') ||
            (id==='local'?v.qualitys.length!==0:!v.qualitys.length || !v.qualitys.every(q=>qualities.has(q)))) throw code('bad-source')
        tmp.set(id,{actions:new Set(v.actions),qualitys:new Set(v.qualitys)})
      }
      if (!tmp.size) throw code('bad-init')
      sources=tmp
    },
    request(url,options,callback) {
      const parent=scope.getStore()
      if (!parent || parent.signal.aborted || typeof callback!=='function') throw code('bad-callback-context')
      httpUrl(url)
      const inner=new AbortController()
      const stop=()=>inner.abort(code('cancelled'))
      parent.signal.addEventListener('abort',stop,{once:true})
      let timer
      if (Number.isFinite(options?.timeout) && options.timeout>0) {
        timer=setTimeout(()=>inner.abort(code('request-timeout')),options.timeout)
      }
      let settled=false
      const cleanup=()=>{
        clearTimeout(timer)
        parent.signal.removeEventListener('abort',stop)
        inner.signal.removeEventListener('abort',abort)
      }
      const finish=(err,resp)=>{
        if (settled) return
        settled=true
        cleanup()
        try { callback(err,resp,resp?.body) } catch (error) { parent.abort(error) }
      }
      const abort=()=>finish(inner.signal.reason)
      inner.signal.addEventListener('abort',abort,{once:true})
      Promise.resolve().then(()=>{
        if (inner.signal.aborted) return
        return transport({url,options:structuredClone(options??{}),signal:inner.signal})
      }).then(r=>finish(null,r),e=>finish(e))
      return stop
    },
    utils:Object.freeze({buffer:Object.freeze({
      from:(data,encoding)=>Buffer.from(data,encoding),
      bufToString:(buf,encoding)=>buf.toString(encoding)
    })})
  })
  register(lx)
  if (!sources) throw code('missing-init')

  async function invoke({source,action,musicInfo,type}, {signal,timeout=1000}={}) {
    const available=sources.get(source)
    if (!available?.actions.has(action)) throw code('unsupported-action')
    if (!musicInfo || typeof musicInfo!=='object' || Array.isArray(musicInfo)) throw code('bad-music-info')
    if (action==='musicUrl' && (source==='local'?type!==null:!available.qualitys.has(type))) throw code('unsupported-quality')
    if (!Number.isFinite(timeout) || timeout<=0) throw code('bad-timeout')
    if (signal?.aborted) throw code('cancelled')
    const payload={source,action,info:{musicInfo:structuredClone(musicInfo)}}
    if (action==='musicUrl') payload.info.type=type
    const parent=new AbortController()
    const cancel=()=>parent.abort(code('cancelled'))
    signal?.addEventListener('abort',cancel,{once:true})
    const timer=setTimeout(()=>parent.abort(code('resolve-timeout')),timeout)
    const onAbort=new Promise((_,reject)=>parent.signal.addEventListener('abort',()=>reject(parent.signal.reason),{once:true}))
    // Register before invoking so a synchronous abort is never missed.
    try {
      const op=scope.run(parent,()=>Promise.resolve().then(()=>{
        if (parent.signal.aborted) throw parent.signal.reason
        const reply=handler(payload)
        if (!(reply instanceof Promise)) throw code('expected-promise')
        return reply
      }))
      const value=await Promise.race([op,onAbort])
      if (action==='musicUrl' || action==='pic') return httpUrl(value)
      if (!value || typeof value.lyric!=='string' ||
          !['tlyric','rlyric','lxlyric'].every(k=>value[k]==null || typeof value[k]==='string')) throw code('bad-lyrics')
      return structuredClone(value)
    } finally {
      clearTimeout(timer)
      signal?.removeEventListener('abort',cancel)
      parent.abort(code('closed'))
    }
  }

  return {invoke}
}
