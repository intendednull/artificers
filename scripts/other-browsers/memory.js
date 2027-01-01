// Requested WebGL storage, excluding driver-side padding and copies. No retained GL objects.
(() => {
  const g = WebGL2RenderingContext.prototype;
  const bindings = {}, objects = new WeakMap(), groups = {}, unknown = new Set();
  let total=0, peak=0, active=0, wasm=0;
  const native = devicePixelRatio;
  const variant = new URLSearchParams(location.search).get('dpr') || 'auto';
  const sizes = {};
  for (const [bytes,formats] of [
    [1,'R8 R8UI R8I RED ALPHA LUMINANCE'],
    [2,'RG8 RG8UI RG8I R16F R16UI RG RGB565 RGBA4 DEPTH_COMPONENT16'],
    [3,'RGB8 RGB SRGB8 DEPTH_COMPONENT24'],
    [4,'RGBA8 RGBA8UI RGBA8I RGB10_A2 RGBA SRGB8_ALPHA8 RG16F RG16UI R32F R32UI R32I DEPTH24_STENCIL8 DEPTH_COMPONENT32F R11F_G11F_B10F'],
    [8,'RGBA16F RGBA16UI RG32F RG32UI DEPTH32F_STENCIL8'],[16,'RGBA32F RGBA32UI'],
  ]) for (const name of formats.split(' ')) sizes[g[name]]=bytes;
  function bpp(fmt) {
    if (!sizes[fmt]) unknown.add(fmt);
    return sizes[fmt] || 4;
  }
  function hook(name,fn) {
    const call=g[name];
    g[name]=function(...args) {
      if (this.canvas.id==='artificers' && !this.isContextLost()) fn(...args);
      return call.apply(this,args);
    };
  }
  function remove(obj,level) {
    const records=objects.get(obj);
    if (!records) return;
    for (const [key,[label,bytes]] of records) if (level===undefined || key===level) {
      total-=bytes;
      groups[label]-=bytes;
      records.delete(key);
    }
  }
  function store(obj,label,bytes,level=0) {
    if (!obj || !Number.isFinite(bytes)) return;
    remove(obj,level);
    if (!objects.has(obj)) objects.set(obj,new Map());
    objects.get(obj).set(level,[label,bytes]);
    groups[label]=(groups[label]||0)+bytes;
    total+=bytes;
    peak=Math.max(peak,total);
  }
  for (const kind of ['Texture','Buffer','Renderbuffer']) {
    hook('bind'+kind,(t,obj)=>{bindings[kind==='Texture'?active+':'+t:t]=obj;});
    hook('delete'+kind,obj=>remove(obj));
  }
  hook('activeTexture',v=>{active=v-g.TEXTURE0;});
  hook('bufferData',(t,src,usage,offset=0,len=0)=>{
    const bytes=typeof src==='number'?src:(len || (src.length-offset))*src.BYTES_PER_ELEMENT || src.byteLength;
    store(bindings[t],'buffer '+t,bytes);
  });
  function rb(t,s,f,w,h) {
    store(bindings[t],'rb '+f+' '+w+'x'+h+' x'+s,w*h*bpp(f)*Math.max(1,s));
  }
  hook('renderbufferStorage',(t,...args)=>rb(t,1,...args));
  hook('renderbufferStorageMultisample',rb);
  function texture(t,l,f,w,h,d,levels) {
    let bytes=0;
    const label='tex '+f+' '+w+'x'+h+'x'+d;
    for(let i=0;i<levels;i++) {
      bytes+=w*h*d*bpp(f);
      w=Math.max(1,w>>1); h=Math.max(1,h>>1);
      if(t===g.TEXTURE_3D) d=Math.max(1,d>>1);
    }
    store(bindings[active+':'+t],label,bytes,l);
  }
  hook('texStorage2D',(t,n,f,w,h)=>texture(t,0,f,w,h,1,n));
  hook('texStorage3D',(t,n,f,w,h,d)=>texture(t,0,f,w,h,d,n));
  hook('texImage2D',(t,l,f,w,h,src)=>texture(t,l,f,src?.width??w,src?.height??h,1,1));
  hook('texImage3D',(t,l,f,w,h,d)=>texture(t,l,f,w,h,d,1));
  for (const name of ['instantiate','instantiateStreaming']) {
    const fn=WebAssembly[name];
    WebAssembly[name]=async function(...args) {
      const r=await fn.apply(this,args);
      wasm=(r.instance??r).exports.memory || wasm;
      return r;
    };
  }
  function report(event) {
    const c=document.getElementById('artificers');
    const canvas=[c?.width||0,c?.height||0];
    const data={variant,event,ms:Math.round(performance.now()),viewport:[innerWidth,innerHeight,native,devicePixelRatio],
      canvas,rgba:canvas[0]*canvas[1]*4,wasm:wasm?.buffer?.byteLength,total,peak,unknown:[...unknown],
      groups:Object.fromEntries(Object.entries(groups).filter(x=>x[1]>0).sort((a,b)=>b[1]-a[1]))};
    navigator.sendBeacon('/telemetry',JSON.stringify(data));
  }
  setInterval(()=>report('sample'),1000);
  for (const event of ['webglcontextlost','webglcontextrestored']) addEventListener(event,()=>report(event),true);
})();
