// full reader for .nbs, all versions
const fs=require('fs');
exports.read=p=>{const b=fs.readFileSync(p);let at=0;const sh=()=>{at+=2;return b.readUInt16LE(at-2)},by=()=>b[at++],tx=()=>{const n=b.readUInt32LE(at);at+=4+n;return b.toString('latin1',at-n,at)};
let first=sh(),ver=0,van=10,len=first;if(first===0){ver=by();van=by();if(ver>=3)len=sh()}const layers=sh();const [name,author,orig,desc]=[tx(),tx(),tx(),tx()];const tempo=sh()/100;at+=3;at+=20;tx();if(ver>=4)at+=4;
const n=[];let t=-1;for(;;){const j=sh();if(!j)break;t+=j;let l=-1;for(;;){const k=sh();if(!k)break;l+=k;const o={t,l,i:by(),k:by(),v:100,p:100,f:0};if(ver>=4){o.v=by();o.p=by();o.f=b.readInt16LE(at);at+=2}n.push(o)}}
const L=[];for(let i=0;i<layers&&at<b.length;i++){const nm=tx();if(ver>=4)by();const v=by();const pan=ver>=2?by():100;L.push({nm,v,pan})}
const own=[];const c=at<b.length?by():0;for(let i=0;i<c;i++)own.push({name:tx(),file:tx(),key:by(),press:by()});return{ver,van,name,author,orig,desc,tempo,n,L,own}};
if(require.main===module)for(const p of process.argv.slice(2)){try{const s=exports.read(p);const c={};s.n.forEach(x=>c[x.i]=(c[x.i]||0)+1);console.log(p.split(/[\\/]/).pop(),'v'+s.ver,'tempo',s.tempo,'notes',s.n.length,'van',s.van,'|',s.author,'|',s.desc.slice(0,80),'| own:',s.own.map((o,i)=>`${o.file}@${o.key} x${c[s.van+i]||0}`).join(', '),'| max vol',Math.max(...s.n.map(x=>x.v)))}catch(e){console.log(p,e.message)}}
