//! Compiles every shader we ship as the browser would, without a GPU.
//!
//! Bevy resolves the imports and `naga` checks the result, so a mistake in a
//! `.wesl` file fails here and not on a player's screen.

use std::time::{Duration, Instant};

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{RenderCreation, WgpuSettings};
use bevy::shader::{ShaderCache, ShaderCacheError, ShaderCacheSource, ShaderDefVal};
use bevy::sprite_render::SpriteRenderPlugin;

type Cache = ShaderCache<(), ()>;

/// An app that holds Bevy's own shaders, which ours import, and a cache that
/// checks shaders.
fn library() -> (App, Cache) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        WindowPlugin::default(),
        // No backends: the shaders are registered, and no GPU is opened.
        RenderPlugin {
            render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                backends: None,
                ..default()
            })),
            ..default()
        },
        SpriteRenderPlugin,
    ));
    let cache = ShaderCache::new((), |(), source, _| {
        let ShaderCacheSource::Wgsl(code) = source else {
            panic!("only WGSL ships");
        };
        let fail = ShaderCacheError::CreateShaderModule;
        let module =
            naga::front::wgsl::parse_str(&code).map_err(|e| fail(e.emit_to_string(&code)))?;
        // No optional capabilities, as in WebGL2.
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|e| fail(e.emit_to_string(&code)))?;
        Ok(())
    });
    (app, cache)
}

fn compile((app, cache): &mut (App, Cache), name: &str, code: String) -> Result<(), String> {
    let id = Handle::<Shader>::default().id();
    cache.set_shader(
        id,
        Shader::from_wesl(code, format!("embedded://client/{name}")),
    );
    // The group Bevy gives every 2D material.
    let group = ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 2);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match cache.get(0, id, std::slice::from_ref(&group)) {
            Ok(_) => return Ok(()),
            // Bevy loads its embedded shaders in the background.
            Err(ShaderCacheError::ShaderImportNotYetAvailable) if Instant::now() < deadline => {
                app.world_mut().run_schedule(PreUpdate);
                std::thread::sleep(Duration::from_millis(2));
                for (id, shader) in app.world().resource::<Assets<Shader>>().iter() {
                    cache.set_shader(id, shader.clone());
                }
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

#[test]
fn every_shader_compiles() {
    let mut library = library();
    let mut broken = Vec::new();
    let mut names = Vec::new();
    let mut folders = vec![std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src"
    ))];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "wesl" || e == "wgsl") {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                let code = std::fs::read_to_string(&path).unwrap();
                if let Err(error) = compile(&mut library, &name, code) {
                    broken.push(format!("{name}: {error}"));
                }
                names.push(name);
            }
        }
    }
    assert!(
        names.iter().any(|n| n == "gas.wesl"),
        "found only {names:?}"
    );
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}

#[test]
fn a_reserved_word_does_not_compile() {
    let mut library = library();
    let shader = |name: &str| {
        format!(
            "import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;
            @fragment
            fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {{
                let {name} = in.uv.x;
                return vec4({name});
            }}"
        )
    };
    assert_eq!(compile(&mut library, "good.wesl", shader("cloud")), Ok(()));
    let error = compile(&mut library, "bad.wesl", shader("shared")).unwrap_err();
    assert!(error.contains("shared"), "{error}");
}
