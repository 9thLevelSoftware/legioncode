pub fn is_valid_preparation_knowledge_path(path: &str) -> bool {
    if !super::super::is_valid_input_path(path)
        || path != path.trim()
        || path.contains(['~', '*', '?', '[', ']', '\\'])
    {
        return false;
    }
    let lower = path.to_ascii_lowercase();
    if lower.contains(".ssh/") {
        return false;
    }
    let protected = [
        ".legion-cli/workflow",
        ".legion-cli/audit/governance",
        ".legion-cli/audit/http-governed",
        ".legion-cli/audit/delivery",
        ".legion-cli/audit/delivery-export",
        ".legion-cli/audit/raw-logs",
    ];
    if lower == ".legion-cli/config.yaml"
        || lower == ".legion-cli/index"
        || lower.starts_with(".legion-cli/index/")
        || protected.iter().any(|root| {
            lower == *root
                || lower.starts_with(&format!("{root}/"))
                || root.starts_with(&format!("{lower}/"))
        })
    {
        return false;
    }
    !lower.split('/').any(forbidden_segment)
}
fn forbidden_segment(name: &str) -> bool {
    if name != name.trim_end_matches(['.', ' '])
        || [
            "node_modules",
            ".git",
            ".venv",
            "venv",
            "vendor",
            "target",
            ".ssh",
            ".aws",
            ".azure",
            ".gcloud",
            ".npmrc",
            ".pypirc",
            ".netrc",
            ".git-credentials",
            "kubeconfig",
            "id_rsa",
            "id_rsa.pub",
            "id_ed25519",
            "id_ed25519.pub",
            "authorized_keys",
        ]
        .contains(&name)
        || name == ".env"
        || name.starts_with(".env.")
        || name == "tfstate"
        || name.starts_with("tfstate.")
        || name.ends_with(".tfstate")
        || name.contains(".tfstate.")
        || name.ends_with(".tfvars")
        || name.ends_with(".tfvars.json")
        || [
            ".pem",
            ".key",
            ".p12",
            ".pfx",
            ".jks",
            ".keystore",
            ".credentials",
        ]
        .iter()
        .any(|suffix| name.ends_with(suffix))
    {
        return true;
    }
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    [
        "json",
        "yaml",
        "yml",
        "toml",
        "ini",
        "txt",
        "md",
        "xml",
        "conf",
        "cfg",
        "properties",
        "env",
        "log",
    ]
    .contains(&extension)
        && [
            "credential",
            "credentials",
            "secret",
            "secrets",
            "token",
            "tokens",
            "clientsecret",
            "clientsecrets",
            "client_secret",
            "client_secrets",
            "client-secret",
            "client-secrets",
            "serviceaccount",
            "serviceaccounts",
            "service_account",
            "service_accounts",
            "service-account",
            "service-accounts",
        ]
        .iter()
        .any(|prefix| {
            stem == *prefix
                || stem
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with(['.', '_', '-']))
        })
}
