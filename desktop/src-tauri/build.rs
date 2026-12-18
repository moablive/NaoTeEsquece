fn main() {
    // `notificar` é o ÚNICO comando que a página pode chamar. Declarado no manifesto do app, ele deixa de ser
    // liberado a todos por padrão e passa a exigir a permissão `allow-notificar` (ver capabilities/principal.json).
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&["notificar"])),
    )
    .expect("falha ao gerar o manifesto do app");
}
