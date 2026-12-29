fn main() {
    let files=content::builtin::files();
    let set=content::load(&files).unwrap();
    let world=content::compile(&set).unwrap();
    let present=content::load_presentation(&files,&set).unwrap();
    let sound=audio::DirectorConfig::from_audio_ron(&files["audio.ron"]).unwrap();
    let elements=audio::ElementSounds::from_ron(&files["element-sounds.ron"]).unwrap();
    let raw=serde_json::to_vec(&(&world,&set.materials,&present)).unwrap();
    let (t,m,p):(sim::Tables,Vec<content::schema::Material>,content::present::Presentation)=serde_json::from_slice(&raw).unwrap();
    assert!(t==world && p==present && m.len()==set.materials.len());
    println!("world {:016x}, {} bytes",t.content_hash,raw.len());
    std::fs::write("crates/client/src/data.json",raw).unwrap();
    let raw=serde_json::to_vec(&(&sound,&elements)).unwrap();
    let (s,e):(audio::DirectorConfig,audio::ElementSounds)=serde_json::from_slice(&raw).unwrap();
    assert!(s==sound && e==elements);
    std::fs::write("crates/client/src/sound.json",raw).unwrap();
}
