import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
const b=readFileSync(process.argv[2]);
let p=8;
const u=()=>{let n=0,k=1,v;do{v=b[p++];n+=(v&127)*k;k*=128}while(v&128);return n};
const name=()=>{const len=u();const a=b.toString('utf8',p,p+len);p+=len;return a};
const names={},code=[];
while(p<b.length){
 const id=b[p++],len=u(),end=p+len;
 if(id===0&&name()==='name')while(p<end){
    const type=b[p++],n=u(),to=p+n;
    if(type===1)for(let i=u();i>0;i--){
       const index=u();names[index]=name().replaceAll(/::h[a-f0-9]{16}/g,'').replaceAll(/[^ ]*\/[^ ]*/g,'?').slice(0,500);
    }
    p=to;
 }
 if(id===10)for(let i=u();i>0;i--){const size=u();code.push(size);p+=size}
 p=end;
}
const imported=WebAssembly.Module.imports(new WebAssembly.Module(b)).filter(x=>x.kind==='function').length;
mkdirSync('pictures',{recursive:true});
writeFileSync('pictures/names.json',JSON.stringify(code.map((n,i)=>[i+imported,n,names[i+imported]])));
console.log(code.length,'functions',Object.keys(names).length,'names');
