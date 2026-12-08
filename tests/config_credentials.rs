use flowctl::config::{
    load_credentials, resolve_credentials, save_credentials, Credentials, ResolvedConfig,
};
use std::fs;

#[test]
fn test_save_and_load_credentials() {
    let temp = tempfile::tempdir().unwrap();
    let cred_file = temp.path().join("fls/credentials.json");

    let creds = Credentials {
        server_url: "https://custom.fls.dev".to_string(),
        api_key: "fls_secret_token_123".to_string(),
    };

    save_credentials(&cred_file, &creds).expect("save credentials");
    assert!(cred_file.exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::metadata(&cred_file).unwrap().permissions();
        assert_eq!(
            perms.mode() & 0o777,
            0o600,
            "credentials file must be chmod 0600"
        );
    }

    let loaded = load_credentials(&cred_file)
        .expect("load credentials")
        .expect("found");
    assert_eq!(loaded, creds);
}

#[test]
fn test_resolve_credentials_priority() {
    let temp = tempfile::tempdir().unwrap();
    let cred_file = temp.path().join("credentials.json");

    let file_creds = Credentials {
        server_url: "https://from-file.fls.dev".to_string(),
        api_key: "file_key".to_string(),
    };
    save_credentials(&cred_file, &file_creds).unwrap();

    // 1. Only file present: file values used
    // Temporarily unset env vars in case they are set in the environment
    unsafe {
        std::env::remove_var("FLS_SERVER_URL");
        std::env::remove_var("FLS_API_KEY");
    }
    let res = resolve_credentials(None, None, Some(&cred_file)).unwrap();
    assert_eq!(
        res,
        ResolvedConfig {
            server_url: "https://from-file.fls.dev".to_string(),
            api_key: Some("file_key".to_string()),
        }
    );

    // 2. Env vars override file
    unsafe {
        std::env::set_var("FLS_SERVER_URL", "https://from-env.fls.dev");
        std::env::set_var("FLS_API_KEY", "env_key");
    }
    let res = resolve_credentials(None, None, Some(&cred_file)).unwrap();
    assert_eq!(
        res,
        ResolvedConfig {
            server_url: "https://from-env.fls.dev".to_string(),
            api_key: Some("env_key".to_string()),
        }
    );

    // 3. CLI args override env vars
    let res = resolve_credentials(
        Some("https://from-cli.fls.dev"),
        Some("cli_key"),
        Some(&cred_file),
    )
    .unwrap();
    assert_eq!(
        res,
        ResolvedConfig {
            server_url: "https://from-cli.fls.dev".to_string(),
            api_key: Some("cli_key".to_string()),
        }
    );

    // Cleanup env vars
    unsafe {
        std::env::remove_var("FLS_SERVER_URL");
        std::env::remove_var("FLS_API_KEY");
    }

    // 4. Default fallback when no CLI, env, or file is present points to https://flowsorcery.com
    let missing = temp.path().join("does-not-exist.json");
    let fallback = resolve_credentials(None, None, Some(&missing)).unwrap();
    assert_eq!(fallback.server_url, "https://flowsorcery.com");
    assert_eq!(fallback.api_key, None);
}
