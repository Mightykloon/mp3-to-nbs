// score.js <truth.nbs> <got.nbs>: like truth.js, but follows a slow drift between the two in windows of 4 s
const {read}=require('./nbsinfo.js');const [,,tf,gf]=process.argv;
const I=['Harp','Bass','Kick','Snare','Click','Guitar','Flute','Bell','Chime','Xylo','IronX','Cow','Didg','Bit','Banjo','Pling'];
const load=f=>{const s=read(f);const m=new Map();for(const n of s.n){const o={t:n.t,at:n.t/s.tempo,k:Math.round(n.k+(n.f<-60?-1:n.f>60?1:0)),v:n.v,i:n.i<s.van?I[n.i]:s.own[n.i-s.van].file.replace(/^minecraft\//,'').replace('.ogg','')};const k=n.t+'/'+o.i+'/'+o.k;const p=m.get(k);if(p)p.v=Math.max(p.v,o.v);else m.set(k,o)}return[...m.values()].sort((a,b)=>a.at-b.at)};
const T=load(tf),G=load(gf);if(!G.some(n=>/orb/.test(n.i)))for(const n of T)if(n.i==='random/orb'){n.i='Bell';n.k+=9;while(n.k>57)n.k-=12}
const key=n=>n.i+':'+n.k;const GG=new Map();for(const n of G)(GG.get(key(n))||GG.set(key(n),[]).get(key(n))).push(n);
const TOL=0.056,W=4,end=Math.max(...T.map(n=>n.at));const near=(n,off,used)=>{let b=null;for(const a of GG.get(key(n))||[]){if(used&&used.has(a))continue;const e=Math.abs(a.at-n.at-off);if(e<TOL&&(!b||e<b[0]))b=[e,a]}return b};
const wins=[];for(let w=0;w<end;w+=W)wins.push(T.filter(n=>n.at>=w&&n.at<w+W&&n.v>=10));
const hits=(w,off)=>wins[w].reduce((s,n)=>{const b=near(n,off);return s+(b?1.2-b[0]/TOL:0)},0);
const run=o0=>{const path=[];let o=o0,sum=0;for(let w=0;w<wins.length;w++){let b=null;for(let d=-0.24;d<=0.2401;d+=0.02){const h=hits(w,o+d)-Math.abs(d)*0.5;if(!b||h>b[0]+1e-9)b=[h,o+d]}if(wins[w].length>8)o=b[1];path.push(o);sum+=b[0]}return{sum,path}};
let best=null;const last=Math.max(...G.map(n=>n.at));const starts=[];for(let o=-1;o<Math.min(last-end*0.8,end*1.2);o+=0.04)starts.push([hits(0,o)+hits(Math.min(1,wins.length-1),o),o]);starts.sort((a,b)=>b[0]-a[0]);
for(const [,o] of starts.slice(0,25)){const r=run(o);if(!best||r.sum>best.sum)best=r}
const off=t=>best.path[Math.min(best.path.length-1,Math.max(0,Math.floor(t/W)))];
const used=new Set(),missed=[],dv=[];const pairs=[];for(const n of T){for(const a of GG.get(key(n))||[]){const e=Math.abs(a.at-n.at-off(n.at));if(e<TOL)pairs.push([e,n,a])}}pairs.sort((a,b)=>a[0]-b[0]);const got=new Set();for(const [,n,a] of pairs)if(!got.has(n)&&!used.has(a)){got.add(n);used.add(a);dv.push([n.v,a.v])}
for(const n of T)if(!got.has(n))missed.push(n);const lo=off(0)-0.03,hi=end+off(end)+0.06;const inside=G.filter(a=>a.at>=lo&&a.at<=hi),wrong=inside.filter(a=>!used.has(a));
const P=got.size/inside.length,R=got.size/T.length,p=v=>(100*v).toFixed(1);
console.log(gf.split('/').pop().padEnd(24),'right',p(P),'found',p(R),'F',p(2*P*R/(P+R)),`| ${got.size} hits ${missed.length} missed ${wrong.length} wrong of ${T.length} | offset ${best.path[0].toFixed(2)}..${best.path[best.path.length-1].toFixed(2)}`);
// the sounds that no note block has, by themselves
const other=l=>l.filter(n=>!I.includes(n.i)).length,all=other(T);if(all||other(inside))console.log('  other sounds:',`${other([...got])} hits ${other(missed)} missed ${other(wrong)} wrong of ${all}`);
if(!process.env.Q){const cnt=l=>{const o={};l.forEach(n=>o[n.i]=(o[n.i]||0)+1);return Object.entries(o).map(([k,v])=>k+' '+v).join(', ')};
console.log('  missed:',cnt(missed),'| wrong:',cnt(wrong),'| truth:',cnt(T));
const q=[1,3,6,10,15,20,30,41,101];console.log('  missed by true volume:',q.slice(0,-1).map((v,i)=>`${v}+: ${missed.filter(n=>n.v>=v&&n.v<q[i+1]).length}/${T.filter(n=>n.v>=v&&n.v<q[i+1]).length}`).join('  '));
console.log('  wrong by volume:',q.slice(0,-1).map((v,i)=>`${v}+: ${wrong.filter(n=>n.v>=v&&n.v<q[i+1]).length}`).join('  '));
const tv=[...new Set(dv.map(d=>d[0]))].sort((a,b)=>a-b);console.log('  true volume -> median written:',tv.map(v=>{const m=dv.filter(d=>d[0]===v).map(d=>d[1]).sort((a,b)=>a-b);return v+'->'+m[m.length>>1]}).join(' '))}
