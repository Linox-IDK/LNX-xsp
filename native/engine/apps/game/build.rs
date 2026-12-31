//! `lnx-native.exe` says which of Microsoft's Direct3D 12 runtimes it wants, as every program that brings one: by two names it exports.
#[path = "../../../build_support/identity.rs"]
mod identity;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../../build_support/identity.rs");
    identity::identity("rustc-link-arg-bins", "lnx-native.exe", "LNX-native: starts the engine");
    identity::identity("rustc-link-arg-cdylib", "lnx_native.dll", "LNX-native: the engine");
    println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKVersion,DATA");
    println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKPath,DATA");
}
