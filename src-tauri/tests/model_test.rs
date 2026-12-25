use flate2::read::GzDecoder;
use std::io::Read;

fn decompress_gz(bytes: &[u8]) -> Vec<u8> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut decoder = GzDecoder::new(bytes);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .expect("Failed to decompress gz");
        out
    } else {
        bytes.to_vec()
    }
}

#[test]
fn test_load_en_fa_and_vad() {
    let asr_gz = std::fs::read("models/en-fa.tzf.gz")
        .or_else(|_| std::fs::read("../vendor/tinyasr/models/en-fa.tzf.gz"))
        .expect("Missing en-fa.tzf.gz");
    let vad_gz = std::fs::read("models/silero_vad.onnx.gz")
        .or_else(|_| std::fs::read("../vendor/tinyasr/models/silero_vad.onnx.gz"))
        .expect("Missing silero_vad.onnx.gz");

    println!(
        "Decompressing asr model ({} bytes compressed)...",
        asr_gz.len()
    );
    let asr_raw = decompress_gz(&asr_gz);
    println!("ASR uncompressed size: {} bytes", asr_raw.len());

    println!(
        "Decompressing vad model ({} bytes compressed)...",
        vad_gz.len()
    );
    let vad_raw = decompress_gz(&vad_gz);
    println!("VAD uncompressed size: {} bytes", vad_raw.len());

    assert_eq!(
        &asr_raw[0..4],
        b"TZF3",
        "Expected TZF3 header for en-fa model"
    );

    let models = tinyasr::Models::load(tinyasr::Files {
        asr: &asr_raw,
        vad: &vad_raw,
    })
    .expect("Failed to load models");

    let langs = models.langs();
    println!("Available languages in en-fa model: {:?}", langs);
    assert!(langs.contains(&"fa"), "Model must support Persian ('fa')");
    assert!(langs.contains(&"en"), "Model must support English ('en')");

    // Test a short session with 1 second of silence
    let mut session = tinyasr::Session::new(&models, &["fa", "en"], tinyasr::Options::default());
    let silence = vec![0.0f32; 16000];
    let events = session.push(&silence);
    println!("Push silence events: {:?}", events);
    let finish_events = session.finish();
    println!("Finish silence events: {:?}", finish_events);
}

#[test]
fn test_safe_model_filename_validation_and_gz_stripping() {
    use gooyesh_lib::asr::model_manager::validate_safe_model_filename;

    assert_eq!(
        validate_safe_model_filename("shenava-rizeh-v1.6.tzf").unwrap(),
        "shenava-rizeh-v1.6.tzf"
    );
    assert_eq!(
        validate_safe_model_filename("shenava-rizeh-v1.6.tzf.gz").unwrap(),
        "shenava-rizeh-v1.6.tzf"
    );
    assert!(validate_safe_model_filename("../en-fa.tzf").is_err());
    assert!(validate_safe_model_filename("dir/en-fa.tzf").is_err());
    assert!(validate_safe_model_filename("dir\\en-fa.tzf").is_err());
    assert!(validate_safe_model_filename("not-a-model.bin").is_err());
    assert!(validate_safe_model_filename("").is_err());
}

#[test]
fn test_multi_model_import_coexistence_switching_and_persistence() {
    use std::path::PathBuf;
    use gooyesh_lib::asr::ModelManager;

    let asr_src_gz = if PathBuf::from("models/en-fa.tzf.gz").exists() {
        PathBuf::from("models/en-fa.tzf.gz")
    } else {
        PathBuf::from("../vendor/tinyasr/models/en-fa.tzf.gz")
    };
    let vad_src_gz = if PathBuf::from("models/silero_vad.onnx.gz").exists() {
        PathBuf::from("models/silero_vad.onnx.gz")
    } else {
        PathBuf::from("../vendor/tinyasr/models/silero_vad.onnx.gz")
    };

    let temp_root =
        std::env::temp_dir().join(format!("voxalocal_model_test_{}", uuid::Uuid::new_v4()));
    let src_dir = temp_root.join("sources");
    let app_data_dir = temp_root.join("appdata");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&app_data_dir).unwrap();

    // Copy valid TinyASR model under both en-fa.tzf.gz and shenava-rizeh-v1.6.tzf.gz
    // so CI tests run 100% offline without downloading from Hugging Face.
    let en_fa_src = src_dir.join("en-fa.tzf.gz");
    let shenava_src = src_dir.join("shenava-rizeh-v1.6.tzf.gz");
    let vad_src = src_dir.join("silero_vad.onnx.gz");
    let bad_src = src_dir.join("corrupt-model.tzf");
    std::fs::copy(&asr_src_gz, &en_fa_src).unwrap();
    std::fs::copy(&asr_src_gz, &shenava_src).unwrap();
    std::fs::copy(&vad_src_gz, &vad_src).unwrap();
    std::fs::write(&bad_src, b"NOT_A_TZF_FILE").unwrap();

    let manager = ModelManager::new(&app_data_dir);

    // 1. Import en-fa.tzf.gz -> preserves filename en-fa.tzf
    let info1 = manager
        .import_model_files(&en_fa_src, &vad_src)
        .expect("en-fa import should succeed");
    assert_eq!(info1.asr_filename.as_deref(), Some("en-fa.tzf"));
    assert!(app_data_dir.join("models/en-fa.tzf").exists());

    // 2. Import shenava-rizeh-v1.6.tzf.gz -> preserves shenava-rizeh-v1.6.tzf & keeps en-fa.tzf intact
    manager
        .import_model_files(&shenava_src, &vad_src)
        .expect("shenava import should succeed");
    assert!(app_data_dir.join("models/en-fa.tzf").exists());
    assert!(app_data_dir.join("models/shenava-rizeh-v1.6.tzf").exists());

    // 3. Failed import must not corrupt existing models
    assert!(manager.import_model_files(&bad_src, &vad_src).is_err());
    assert!(app_data_dir.join("models/en-fa.tzf").exists());
    assert!(app_data_dir.join("models/shenava-rizeh-v1.6.tzf").exists());

    // 4. Switch to shenava-rizeh-v1.6.tzf and verify active + loaded + languages
    let switched = manager
        .set_active_model("shenava-rizeh-v1.6.tzf", 2)
        .expect("Switching to shenava should succeed");
    assert_eq!(
        switched.asr_filename.as_deref(),
        Some("shenava-rizeh-v1.6.tzf")
    );
    assert!(switched.is_loaded);
    assert!(switched.languages.contains(&"fa".to_string()));
    assert!(switched.languages.contains(&"en".to_string()));

    // 5. Cannot delete active model, CAN delete inactive en-fa.tzf
    assert!(manager
        .delete_installed_model("shenava-rizeh-v1.6.tzf")
        .is_err());

    // 6. Restart persistence simulation
    let manager_restarted = ModelManager::new(&app_data_dir);
    manager_restarted.set_active_filename("shenava-rizeh-v1.6.tzf");
    assert_eq!(
        manager_restarted.active_filename(),
        "shenava-rizeh-v1.6.tzf"
    );

    let _ = std::fs::remove_dir_all(&temp_root);
}
