import assert from 'node:assert/strict'
import test from 'node:test'
import { createFixtureHost } from './lx_contract.mjs'

const sourceKeys=['kw','kg','tx','wy','mg']
const qualities=['128k','320k','flac','flac24bit']
const all=()=>Object.fromEntries([...sourceKeys.map(k=>[k,{
  type:'music',actions:['musicUrl'],qualitys:qualities.slice()
}]),['local',{type:'music',actions:['musicUrl','pic','lyric'],qualitys:[]}]])
const spec=(source='kw',type='128k',musicInfo={songmid:'0012'})=>({source,type,musicInfo,action:'musicUrl'})
const endpoint='https://synthetic.invalid/request'
const noNetwork=()=>assert.fail('unexpected transport invocation')
function register(lx,fn,data=all()){
  lx.on(lx.EVENT_NAMES.request,fn)
  lx.send(lx.EVENT_NAMES.inited,{sources:data})
}

test('inited is required and advertised capabilities are enforced',async()=>{
  assert.throws(()=>createFixtureHost(()=>{},noNetwork),/missing-init/)
  assert.throws(()=>createFixtureHost(lx=>register(lx,async()=>'',{other:{}}),noNetwork),/bad-source/)
  const h=createFixtureHost(lx=>register(lx,async()=>endpoint,{kw:all().kw}),noNetwork)
  await assert.rejects(h.invoke(spec('tx')),/unsupported-action/)
  await assert.rejects(h.invoke(spec('kw','wav')),/unsupported-quality/)
})
test('passes exact coordinates, nested fields and all four qualities for five platforms',async()=>{
  let expected
  const h=createFixtureHost(lx=>register(lx,async event=>{
    assert.deepEqual(event,expected)
    return 'https://synthetic.invalid/audio?q=flac%2B&sig=a%2Fb'
  }),noNetwork)
  for (const source of sourceKeys) for (const type of qualities){
    const musicInfo={songmid:'009007199254740993',songId:'id',hash:'syn',nested:{subject:[3,'乙']}}
    expected={source,action:'musicUrl',info:{type,musicInfo}}
    assert.equal(await h.invoke(spec(source,type,musicInfo)), 'https://synthetic.invalid/audio?q=flac%2B&sig=a%2Fb')
  }
})
test('synthetic request callback body, headers, options and buffer utilities',async()=>{
  const h=createFixtureHost(lx=>register(lx,async ({info})=>{
    const {from,bufToString}=lx.utils.buffer
    const bytes=from(info.musicInfo.songmid,'hex')
    return new Promise((resolve,reject)=>{
      lx.request(endpoint,{method:'POST',headers:{'X-Fixture':'yes'},form:{id:bufToString(bytes,'utf8')}},
        (err,resp,body)=>err?reject(err):(assert.equal(resp.body,body),resolve(body.url)))
    })
  }),({url,options})=>{
    assert.equal(url,endpoint)
    assert.deepEqual(options,{method:'POST',headers:{'X-Fixture':'yes'},form:{id:'OK'}})
    return {statusCode:200,body:{url:'https://synthetic.invalid/result'}}
  })
  assert.equal(await h.invoke(spec('kw','128k',{songmid:'4f4b'})),'https://synthetic.invalid/result')
})
test('local URL quality is null and local lyric / cover retain their shapes',async()=>{
  const h=createFixtureHost(lx=>register(lx,async ({action,info})=>{
    if (action==='musicUrl'){assert.equal(info.type,null);return endpoint}
    assert.equal(Object.hasOwn(info,'type'),false)
    if (action==='pic') return 'https://synthetic.invalid/png'
    return {lyric:'[00:01.00]合成句',tlyric:null,rlyric:null,lxlyric:'[00:01.000]<0,500>合成句'}
  }),noNetwork)
  assert.equal(await h.invoke(spec('local',null)),endpoint)
  await assert.rejects(h.invoke(spec('local','128k')),/unsupported-quality/)
  assert.match(await h.invoke({...spec('local'),action:'pic'}),/png$/)
  assert.match((await h.invoke({...spec('local'),action:'lyric'})).lxlyric,/合成句$/)
})
test('invalid resolution and non-Promise results are rejected',async()=>{
  for (const value of ['file:///tmp/x','https://foo:bar@synthetic.invalid/path',null]){
    const h=createFixtureHost(lx=>register(lx,async()=>value),noNetwork)
    await assert.rejects(h.invoke(spec()),/bad-url/)
  }
  const h=createFixtureHost(lx=>register(lx,()=>endpoint),noNetwork)
  await assert.rejects(h.invoke(spec()),/expected-promise/)
})
test('rejected promises and adapter status can reach the caller without downgrade',async()=>{
  let attempts=0
  const h=createFixtureHost(lx=>register(lx,async ({info})=>new Promise((resolve,reject)=>{
    attempts++
    assert.equal(info.type,'flac')
    lx.request(endpoint,{},(e,r)=>e?reject(e):r.statusCode===403?reject(new Error('fixture-denied')):resolve(r.body.url))
  })),()=>({statusCode:403,body:{}}))
  await assert.rejects(h.invoke(spec('kw','flac')),/fixture-denied/)
  assert.equal(attempts,1)
})
test('explicit cancellation, query timeout and outer deadline abort synthetic transport',async()=>{
  const hits=[]
  const host=(kind)=>createFixtureHost(lx=>register(lx,async()=>new Promise((resolve,reject)=>{
    const stop=lx.request(endpoint,kind==='query'?{timeout:10}:{},(e,r)=>e?reject(e):resolve(r.body.url))
    if (kind==='explicit') queueMicrotask(stop)
  })),({signal})=>new Promise((_,reject)=>{
    signal.addEventListener('abort',()=>{hits.push(kind);reject(signal.reason)},{once:true})
  }))
  await assert.rejects(host('explicit').invoke(spec()),/cancelled/)
  await assert.rejects(host('query').invoke(spec()),/request-timeout/)
  await assert.rejects(host('outer').invoke(spec(),{timeout:25}),/resolve-timeout/)
  assert.deepEqual(hits,['explicit','query','outer'])
})
test('concurrent resolves isolate cancellation and late result cannot settle again',async()=>{
  const holds=new Map()
  let aStarted
  const ready=new Promise(r=>{aStarted=r})
  const h=createFixtureHost(lx=>register(lx,async ({info})=>new Promise((resolve,reject)=>{
    lx.request(endpoint,{id:info.musicInfo.songmid},(e,r)=>e?reject(e):resolve(r.body.url))
  })),({options})=>new Promise(resolve=>{
    holds.set(options.id,resolve)
    if(options.id==='A') aStarted()
  }))
  const controller=new AbortController()
  const a=h.invoke(spec('kw','128k',{songmid:'A'}),{signal:controller.signal})
  await ready
  const b=h.invoke(spec('kw','128k',{songmid:'B'}))
  await new Promise(r=>setImmediate(r))
  controller.abort()
  await assert.rejects(a,/cancelled/)
  holds.get('A')({body:{url:'https://synthetic.invalid/old'}})
  holds.get('B')({body:{url:'https://synthetic.invalid/current'}})
  assert.equal(await b,'https://synthetic.invalid/current')
})
test('a throwing HTTP callback fails only its own resolve',async()=>{
  const h=createFixtureHost(lx=>register(lx,async ({info})=>new Promise(resolve=>{
    lx.request(endpoint,{},()=>{
      if (info.musicInfo.songmid==='broken') throw new Error('fixture-callback-broke')
      resolve(endpoint)
    })
  })),()=>({statusCode:200,body:{}}))
  await assert.rejects(h.invoke(spec('kw','128k',{songmid:'broken'})),/fixture-callback-broke/)
  assert.equal(await h.invoke(spec()),endpoint)
})
