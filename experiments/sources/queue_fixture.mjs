// Built-in fixture worker. No user scripts, network, or media URL fetching.
import { createInterface } from 'node:readline'
import { createFixtureHost } from './lx_contract.mjs'

const lines = createInterface({input:process.stdin, crlfDelay:Infinity})
const input = lines[Symbol.asyncIterator]()
const output = data => console.log(JSON.stringify(data))
const catalog = {kw:['flac'], wy:['320k','flac']}
try {
  const req = JSON.parse((await input.next()).value)
  if (!('ticket' in req) || req.item !== 'B' || !Object.hasOwn(catalog,req.source) ||
      !['flac','320k'].includes(req.quality)) throw new Error('fixture-only')
  const {ticket,item,source,quality}=req
  const host = createFixtureHost(lx=>{
    lx.on(lx.EVENT_NAMES.request,async ({source:s,action,info})=>{
      if (s!==source || action!=='musicUrl' || info.musicInfo.id!==item || info.type!==quality) {
        throw new Error('request-mismatch')
      }
      output({kind:'ready',ticket})
      if ((await input.next()).value!=='release') throw new Error('not-released')
      return `https://fixture.invalid/${s}/${info.type}/${item}`
    })
    lx.send(lx.EVENT_NAMES.inited,{sources:Object.fromEntries(
      Object.entries(catalog).map(([id,qualitys])=>[id,{type:'music',actions:['musicUrl'],qualitys}])
    )})
  },()=>{throw new Error('transport-disabled')})
  const url=await host.invoke({source,action:'musicUrl',musicInfo:{id:item},type:quality},{timeout:4000})
  output({kind:'resolved',ticket,item,source,quality,url})
} catch (e) {
  output({kind:'failed',error:e.message})
} finally {
  lines.close()
}
