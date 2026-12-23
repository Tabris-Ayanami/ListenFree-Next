"""Real SourceHost JS utility API against Node's documented desktop semantics.
Only generated public RSA key and synthetic inputs; no network, accounts, or files.
Usage: python tests/utils_smoke.py /path/to/listenfree-sourcehost
"""
import json
import subprocess
import sys
from pathlib import Path
import zlib

binary = str(Path(sys.argv[1]).resolve())
vectors = json.loads(subprocess.check_output(["node", "-e", r"""
const c=require('node:crypto');
const z=require('node:zlib');
const data=Buffer.from('合成测试\u0000\u00ff');
const modes=[];
for (const bits of [128,192,256]) for (const mode of ['cbc','ecb']) {
    const key=Buffer.alloc(bits/8,0x23);
    const iv=mode==='cbc'?Buffer.alloc(16,0x45):Buffer.alloc(0);
    const m='aes-'+bits+'-'+mode;
    const cipher=c.createCipheriv(m,key,iv);
    const result=Buffer.concat([cipher.update(data),cipher.final()]);
    modes.push({m,key:key.toString('hex'),iv:iv.toString('hex'),value:result.toString('hex')});
}
const {publicKey}=c.generateKeyPairSync('rsa',{modulusLength:1024,publicExponent:65537});
const pub=publicKey.export({type:'spki',format:'pem'});
const pkcs1=publicKey.export({type:'pkcs1',format:'pem'});
const v=c.publicEncrypt({key:pub,padding:c.constants.RSA_NO_PADDING},Buffer.concat([Buffer.alloc(128-data.length),data]));
console.log(JSON.stringify({data:data.toString('hex'),md5:c.createHash('md5').update(data).digest('hex'),modes,pub,pkcs1,rsa:v.toString('hex'),compressed:z.deflateSync(data).toString('hex'),bomb:z.deflateSync(Buffer.alloc(512*1024+1,65)).toString('hex')}));
"""], text=True))

script = r'''
const V=VECTORS;
const {crypto,zlib}=lx.utils;
const b=Buffer.from(V.data,'hex');
function assert(ok) { if(!ok) throw Error('fixture mismatch'); }
function fails(f){try{f();}catch(_){return true;}return false;}
async function reject(f){try{await f();}catch(_){return true;}return false;}
lx.on(lx.EVENT_NAMES.request, async ({info}) => {
  assert(crypto.md5(b)===V.md5);
  assert(crypto.md5(b.toString('utf8'))===V.md5);
  for(const v of V.modes){
    let result=crypto.aesEncrypt(b,v.m,Buffer.from(v.key,'hex'),Buffer.from(v.iv,'hex'));
    assert(Buffer.isBuffer(result)&&result.toString('hex')===v.value);
  }
  assert(crypto.rsaEncrypt(b,V.pub).toString('hex')===V.rsa);
  assert(crypto.rsaEncrypt(b,V.pkcs1).toString('hex')===V.rsa);
  const r1=crypto.randomBytes(48),r2=crypto.randomBytes(48);
  assert(Buffer.isBuffer(r1)&&r1.length===48&&r1.toString('hex')!==r2.toString('hex'));
  assert(crypto.randomBytes(0).length===0);
  assert((await zlib.inflate(Buffer.from(V.compressed,'hex'))).toString('hex')===V.data);
  const deflated=await zlib.deflate(b);
  assert(Buffer.isBuffer(deflated)&&(await zlib.inflate(deflated)).toString('hex')===V.data);
  assert(fails(()=>crypto.randomBytes(-1)));
  assert(fails(()=>crypto.randomBytes(512*1024+1)));
  assert(fails(()=>crypto.aesEncrypt(b,'bad',Buffer.alloc(16),Buffer.alloc(16))));
  assert(fails(()=>crypto.aesEncrypt(b,'aes-128-cbc',Buffer.alloc(15),Buffer.alloc(16))));
  assert(fails(()=>crypto.rsaEncrypt(Buffer.alloc(129),V.pub)));
  assert(fails(()=>crypto.rsaEncrypt(b,'not a public key')));
  assert(await reject(()=>zlib.inflate(Buffer.from([1,2,3]))));
  assert(await reject(()=>zlib.inflate(Buffer.from(V.compressed.slice(0,-4),"hex"))));
  assert(await reject(()=>zlib.inflate(Buffer.from(V.bomb,'hex'))));
  let capped=false;
  for(let i=0;i<200;i++){if(fails(()=>crypto.md5('test'))){capped=true;break;}}
  assert(capped);
  return {lyric:deflated.toString('hex')};
});
lx.send(lx.EVENT_NAMES.inited,{sources:{local:{name:'Fixture',type:'music',actions:['lyric'],qualitys:[]}}});
'''.replace("VECTORS", json.dumps(vectors))
p=subprocess.Popen([binary],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
def read(): return json.loads(p.stdout.readline())
def send(o):
    p.stdin.write(json.dumps(o,ensure_ascii=False)+"\n");p.stdin.flush()
    out=[]
    while True:
        packet=read()
        if packet["type"]=="idle":return out
        out.append(packet)
        if packet["type"]=="fatal":return out
try:
    assert read()["type"]=="hello"
    assert send({"type":"load","script":script})[0]["type"]=="initialized"
    result=send({"type":"call","id":"utils","event":{"source":"local","action":"lyric","info":{"musicInfo":{}}}})
    assert result[0]["type"]=="result",result
    assert zlib.decompress(bytes.fromhex(result[0]["value"]["lyric"])).hex()==vectors["data"]
    p.stdin.write('{"type":"shutdown"}\n');p.stdin.flush()
    assert p.wait(timeout=5)==0
    assert p.stderr.read()==""
finally:
    if p.poll() is None: p.kill();p.wait()
print("Real QuickJS: Node parity six AES modes, MD5, both RSA public PEM formats, zlib interoperability, OS random bytes and bounded failures passed.")
