//! Fait jouer au vrai tauri-plugin-updater 2.14.1 le chemin check, download, install.
//! Usage : updater-harness <tauri.conf.json du 0.4.4> [fichier de surcharge] [--install]
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::UpdaterExt;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let json = |p: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
    };
    let mut updater = json(&args[0])["plugins"]["updater"].clone();
    let over = json(&args[1])["plugins"]["updater"].clone();
    for (k, v) in over.as_object().unwrap() {
        updater[k] = v.clone();
    }
    let mut context = mock_context(noop_assets());
    context.config_mut().plugins.0.insert("updater".into(), updater);
    context.package_info_mut().version = "0.4.4".parse().unwrap();
    let app = mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .unwrap();

    let result = tauri::async_runtime::block_on(async {
        let Some(update) = app.updater_builder().no_proxy().build()?.check().await? else {
            println!("aucune mise a jour");
            return Ok(());
        };
        println!("version {} url {}", update.version, update.download_url);
        let bytes = update.download(|_, _| {}, || {}).await?;
        println!("signature valide, {} octets", bytes.len());
        if args.iter().any(|a| a == "--install") {
            update.install(bytes)?;
            println!("install() a reussi");
        }
        Ok::<_, tauri_plugin_updater::Error>(())
    });
    if let Err(e) = result {
        println!("ERREUR : {e}");
        std::process::exit(1);
    }
}
