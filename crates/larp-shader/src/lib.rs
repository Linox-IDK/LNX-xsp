//! Xbox Series shaders to host shaders.
//!
//! An Xbox Series shader is a standard DXBC container ([`dxbc`]). Its `DXIL`
//! part ([`dxil`]) may carry Xbox additions around the LLVM bitcode: an
//! `XDAT` table before it indexing blobs after it, among them `xbop`
//! (compiler options) and the zlib-compressed GFX10 code. The bitcode may use
//! console-only intrinsics, so the GFX10 code is translated in general.

pub mod bvh;
pub mod dxbc;
pub mod dxil;
pub mod emit;
pub mod gfx10;
pub mod io;
pub mod ir;
pub mod native;
mod tile_alloc;
pub mod fold;
pub mod resource;
pub mod spill;
pub mod structure;

pub use dxbc::{Container, FourCC, Part};
pub use dxil::{DxilProgram, ShaderKind, XboxExtras};
pub use native::{
    HwStage, NativeProgram, ResourceType, RootParam, RootType, UsedResource, native_programs,
};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ShaderError {
    #[error("not a DXBC container")]
    NotDxbc,
    #[error("malformed shader: {0}")]
    Malformed(&'static str),
    #[error("GFX10 code at {offset:#x}: {reason}")]
    Isa { offset: usize, reason: &'static str },
    /// Valid code the translator cannot handle yet: an opcode name or a construct.
    #[error("GFX10 code at {offset:#x}: {what} is not supported")]
    Unsupported { offset: usize, what: &'static str },
}

/// The translator's own sources, by which translations kept on disk tell
/// whether this translator made them (`larp-gpu` `shader_cache`): a
/// rebuild that changed no file here keeps them (the fork larp-amd,
/// 4436f8f1). Every source file of the crate but the data files of the
/// rules by hash (`emit/by_hash/*.rs` and `emit/sites/table.rs`, the
/// tables read by the code of `emit::by_hash` and `emit::sites`): each
/// translation is kept by what of them applies to its program instead
/// ([`emit::rules_for`]).
pub fn sources() -> &'static [&'static str] {
    &[
        include_str!("bvh.rs"),
        include_str!("dxbc.rs"),
        include_str!("dxil.rs"),
        include_str!("emit/alike.rs"),
        include_str!("emit/bitcode.rs"),
        include_str!("emit/bitcode/loops.rs"),
        include_str!("emit/bitcode/opt.rs"),
        include_str!("emit/bitcode/pairs.rs"),
        include_str!("emit/bitcode/swaps.rs"),
        include_str!("emit/by_hash.rs"),
        include_str!("emit/container.rs"),
        include_str!("emit/counted.rs"),
        include_str!("emit/f16native.rs"),
        include_str!("emit/halves.rs"),
        include_str!("emit/host.rs"),
        include_str!("emit/interphigh.rs"),
        include_str!("emit/intersect.rs"),
        include_str!("emit/lower.rs"),
        include_str!("emit/lower/across.rs"),
        include_str!("emit/lower/buffer.rs"),
        include_str!("emit/lower/floats.rs"),
        include_str!("emit/lower/flow.rs"),
        include_str!("emit/lower/handles.rs"),
        include_str!("emit/lower/idle.rs"),
        include_str!("emit/lower/image.rs"),
        include_str!("emit/lower/inputs.rs"),
        include_str!("emit/lower/interp.rs"),
        include_str!("emit/lower/lanes.rs"),
        include_str!("emit/lower/lds.rs"),
        include_str!("emit/lower/loads.rs"),
        include_str!("emit/lower/masks.rs"),
        include_str!("emit/lower/memory.rs"),
        include_str!("emit/lower/mesh.rs"),
        include_str!("emit/lower/number_rules.rs"),
        include_str!("emit/lower/outputs.rs"),
        include_str!("emit/lower/scalar.rs"),
        include_str!("emit/lower/signature.rs"),
        include_str!("emit/lower/switches.rs"),
        include_str!("emit/lower/vector.rs"),
        include_str!("emit/made.rs"),
        include_str!("emit/meshcounts.rs"),
        include_str!("emit/meshexact.rs"),
        include_str!("emit/mod.rs"),
        include_str!("emit/own_bits.rs"),
        include_str!("emit/postfx.rs"),
        include_str!("emit/rect.rs"),
        include_str!("emit/rayquery.rs"),
        include_str!("emit/sampler.rs"),
        include_str!("emit/shader.rs"),
        include_str!("emit/sites.rs"),
        include_str!("emit/threading.rs"),
        include_str!("emit/validator.rs"),
        include_str!("emit/wave.rs"),
        include_str!("fold.rs"),
        include_str!("gfx10/fields.rs"),
        include_str!("gfx10/mod.rs"),
        include_str!("gfx10/opcodes.rs"),
        include_str!("gfx10/sp3.rs"),
        include_str!("io.rs"),
        include_str!("ir.rs"),
        include_str!("lib.rs"),
        include_str!("native.rs"),
        include_str!("resource.rs"),
        include_str!("spill.rs"),
        include_str!("structure.rs"),
        include_str!("tile_alloc.rs"),
    ]
}

/// The switches the translation of a shader reads (`LARP_...`): part of
/// what a kept translation was made with.
pub const SWITCHES: &[&str] = &[
    "LARP_FOG_TILE_BOUNDS",
    "LARP_LOOP_SHAPE",
    "LARP_LOOP_SHAPE_DEMOTE",
    "LARP_LOOP_SHAPE_OFF",
    "LARP_TILE_ALLOC_PATCH",
    "LARP_WAVE_FOLDED",
    "LARP_WAVE_FOLDED_ONLY",
    "LARP_WAVE_FOLDED_SKIP",
    "LARP_BVH_FENCES",
    "LARP_JOIN_EDGES",
    "LARP_LOOP_EXIT",
    "LARP_MAD64_CARRY_DWORDS",
    "LARP_SIZE_HANDLE_APART",
    "LARP_INTERP_HIGH_HALF",
    "LARP_LEGACY_MUL",
    "LARP_LOOP_REPORT",
    "LARP_MESH_EDGE_FLAGS",
    "LARP_MESH_EXACT",
    "LARP_NEAR_FOLLOWS",
    "LARP_NO_VIGNETTE",
    "LARP_SHADER_LOOP_LIMIT",
    "LARP_SHADER_OPT",
    "LARP_SWAP_STOPS",
    "LARP_UNIFORM_LOOPS",
];

#[cfg(test)]
mod source_tests {
    /// A translator file left out of [`super::sources`] lets the shader cache serve what an older
    /// build translated. Left out on purpose: the tables by hash (each program's key takes its
    /// own, `emit::rules_for`) and the tests.
    #[test]
    fn every_translator_source_is_in_the_cache_key() {
        fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() { walk(&p, out) } else { out.push(p) }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        walk(&src, &mut files);
        let missing: Vec<String> = files
            .iter()
            .filter(|p| p.extension().is_some_and(|x| x == "rs"))
            .filter(|p| !super::sources().contains(&std::fs::read_to_string(p).unwrap().as_str()))
            .map(|p| p.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/"))
            .filter(|p| !p.starts_with("emit/by_hash/") && !p.starts_with("emit/sites/") && !p.ends_with("tests.rs"))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
}
