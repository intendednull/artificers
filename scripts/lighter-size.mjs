import {readFileSync,readdirSync} from 'node:fs';
import {join} from 'node:path';
import {brotliCompressSync} from 'node:zlib';
import {createHash} from 'node:crypto';
const root=process.argv[2], sizes=new Map();
for (const f of readdirSync(root,{recursive:true,withFileTypes:true})) {
 if (!f.isFile()) continue;
 const data=readFileSync(join(f.parentPath,f.name));
 const type=f.name.split('.').pop(), key=['opus','m4a','ttf','js','webp','png','wasm'].includes(type)?type:'other';
 const counts=sizes.get(key)??[0,0,0];
 const br=['opus','m4a','webp','png'].includes(key)?data.length:brotliCompressSync(data).length;
 sizes.set(key,[counts[0]+1,counts[1]+data.length,counts[2]+br]);
 if(type!=='wasm')continue;
 let p=8;
 const u=()=>{let n=0,k=1,v;do{v=data[p++];n+=(v&127)*k;k*=128}while(v&128);return n};
 while(p<data.length){
   const id=data[p++],len=u(),end=p+len;
   console.log('section',id,len,brotliCompressSync(data.subarray(p,end)).length);
   if(id===10){
     const count=u(),dupes=new Set();let waste=0;
     for(let i=0;i<count;i++){
       const n=u(),hash=createHash('sha256').update(data.subarray(p,p+n)).digest('hex');
       if(dupes.has(hash))waste+=n;dupes.add(hash);p+=n;
     }
     console.log('functions',count,'identical',count-dupes.size,'bytes',waste);
   }
   p=end;
 }
}
for(const [name,values] of sizes) console.log(name,...values);
