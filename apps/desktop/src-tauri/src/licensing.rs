//! M42: Offline-verifiable commercial licensing, entitlement gating, and local account metadata.
//!
//! Community (Individual) usage remains free and unrestricted under AGPL-3.0-only with zero
//! account or network requirements. Signed commercial licence keys (`NX1.<payload>.<sig>`) are
//! verified strictly offline on this device with Ed25519 (`ring::signature::ED25519`) and stored
//! inside encrypted SQLite (`license.token` / `license.account`). No telemetry or licence
//! check-in ever leaves the device.

use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::keychain::decode_hex;
use crate::learn::{load_kv, store_kv};
use crate::{now_secs, AppState};

pub const LICENSE_TOKEN_KEY: &str = "license.token";
pub const LICENSE_ACCOUNT_KEY: &str = "license.account";
pub const INSTALL_ID_KEY: &str = "license.install_id";

/// Canonical Ed25519 public key for Nexonic Technologies offline licence verification.
/// Release builds can override this with `NEXONIC_LICENSE_PUBKEY_HEX` (64 hex chars).
const FALLBACK_PUBLIC_KEY: [u8; 32] = [
    0x0a, 0xae, 0x95, 0xe9, 0x37, 0x6d, 0x34, 0xb9, 0x57, 0xb4, 0x61, 0xc2, 0x64, 0x99, 0xe7, 0x40,
    0x0a, 0x76, 0x19, 0xab, 0x7f, 0xf9, 0xaa, 0x4d, 0xc1, 0x62, 0x3f, 0xf5, 0xcc, 0x19, 0xd7, 0x32,
];

#[cfg(test)]
const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn default_public_key() -> [u8; 32] {
    option_env!("NEXONIC_LICENSE_PUBKEY_HEX")
        .and_then(|hex| decode_hex(hex.as_bytes()).ok())
        .map_or(FALLBACK_PUBLIC_KEY, |k| *k)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LicenseTier {
    #[default]
    Community,
    Pro,
    Team,
    Enterprise,
}

impl LicenseTier {
    pub fn source_license(self) -> &'static str {
        match self {
            Self::Community => "AGPL-3.0-only",
            Self::Pro | Self::Team | Self::Enterprise => "Commercial",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicensePayload {
    pub key_id: String,
    pub tier: LicenseTier,
    pub holder: String,
    #[serde(default)]
    pub organization: String,
    #[serde(default)]
    pub email: String,
    pub seats: u32,
    pub issued_at: u64,
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub features: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedLicenseView {
    pub key_id: String,
    pub tier: LicenseTier,
    pub holder: String,
    pub organization: String,
    pub email: String,
    pub seats: u32,
    pub issued_at: u64,
    pub expires_at: Option<u64>,
    pub expired: bool,
    pub features: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountProfile {
    pub organization: String,
    pub email: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanFeature {
    pub id: String,
    pub label: String,
    pub unlocked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicensingStatus {
    pub install_id: String,
    pub active_tier: LicenseTier,
    pub source_license: String,
    pub state: String,
    pub license: Option<VerifiedLicenseView>,
    pub account: AccountProfile,
    pub seats: u32,
    pub features: Vec<PlanFeature>,
    pub verify_error: Option<String>,
}

fn clean_inline(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Encodes bytes as unpadded URL-safe Base64 (RFC 4648 section 5).
#[cfg(test)]
pub fn b64url_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 4).div_ceil(3));
    for chunk in data.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map(u32::from).unwrap_or(0);
        let b2 = chunk.get(2).copied().map(u32::from).unwrap_or(0);
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(B64_ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

fn b64url_val(b: u8) -> Result<u8, String> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'-' | b'+' => Ok(62),
        b'_' | b'/' => Ok(63),
        _ => Err("License token contains invalid encoding characters.".into()),
    }
}

/// Decodes unpadded URL-safe Base64 into raw bytes.
pub fn b64url_decode(input: &str) -> Result<Vec<u8>, String> {
    let trimmed = input.trim().trim_end_matches('=');
    let bytes = trimmed.as_bytes();
    if bytes.len() % 4 == 1 {
        return Err("License token has invalid Base64 length.".into());
    }
    let mut out = Vec::with_capacity((bytes.len() * 3) / 4);
    for chunk in bytes.chunks(4) {
        let v0 = u32::from(b64url_val(chunk[0])?);
        let v1 = u32::from(b64url_val(chunk[1])?);
        let v2 = if chunk.len() > 2 {
            u32::from(b64url_val(chunk[2])?)
        } else {
            0
        };
        let v3 = if chunk.len() > 3 {
            u32::from(b64url_val(chunk[3])?)
        } else {
            0
        };
        let triple = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((triple >> 16) & 0xff) as u8);
        if chunk.len() > 2 {
            out.push(((triple >> 8) & 0xff) as u8);
        }
        if chunk.len() > 3 {
            out.push((triple & 0xff) as u8);
        }
    }
    Ok(out)
}

fn validate_payload(p: LicensePayload) -> Result<LicensePayload, String> {
    let key_id = clean_inline(&p.key_id);
    if key_id.is_empty() || key_id.chars().count() > 64 {
        return Err("License key ID is missing or too long.".into());
    }
    if p.tier == LicenseTier::Community {
        return Err("Signed commercial keys must target Pro, Team, or Enterprise.".into());
    }
    let holder = clean_inline(&p.holder);
    if holder.is_empty() || holder.chars().count() > 80 {
        return Err("License holder name is missing or too long.".into());
    }
    let organization = clean_inline(&p.organization);
    if organization.chars().count() > 80 {
        return Err("License organization is too long.".into());
    }
    let email = clean_inline(&p.email);
    if email.chars().count() > 120 {
        return Err("License email is too long.".into());
    }
    if p.seats == 0 || p.seats > 10_000 {
        return Err("License seat count must be between 1 and 10,000.".into());
    }
    let features = p
        .features
        .into_iter()
        .map(|f| clean_inline(&f))
        .filter(|f| !f.is_empty() && f.chars().count() <= 48)
        .take(16)
        .collect();
    Ok(LicensePayload {
        key_id,
        tier: p.tier,
        holder,
        organization,
        email,
        seats: p.seats,
        issued_at: p.issued_at,
        expires_at: p.expires_at,
        features,
    })
}

/// Verifies a signed `NX1.<payload>.<sig>` token offline against an Ed25519 public key.
pub fn verify_token_with_key(
    raw: &str,
    public_key: &[u8; 32],
    now: u64,
) -> Result<VerifiedLicenseView, String> {
    let cleaned = raw.trim();
    if cleaned.is_empty() || cleaned.len() > 4096 {
        return Err("Enter a valid NX1 license key (up to 4,096 characters).".into());
    }
    let mut parts = cleaned.split('.');
    let prefix = parts.next().unwrap_or("");
    let payload_b64 = parts.next().unwrap_or("");
    let sig_b64 = parts.next().unwrap_or("");
    if prefix != "NX1" || payload_b64.is_empty() || sig_b64.is_empty() || parts.next().is_some() {
        return Err("License key must use the signed NX1.<payload>.<signature> format.".into());
    }
    let sig = b64url_decode(sig_b64)?;
    if sig.len() != 64 {
        return Err("License signature has unexpected length.".into());
    }
    let signed_msg = format!("NX1.{payload_b64}");
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(signed_msg.as_bytes(), &sig)
        .map_err(|_| {
            "License signature could not be verified with Nexonic public key.".to_string()
        })?;

    let payload_bytes = b64url_decode(payload_b64)?;
    let parsed: LicensePayload = serde_json::from_slice(&payload_bytes)
        .map_err(|_| "Verified token contained unreadable license metadata.".to_string())?;
    let clean = validate_payload(parsed)?;
    let expired = clean.expires_at.is_some_and(|exp| now >= exp);
    Ok(VerifiedLicenseView {
        key_id: clean.key_id,
        tier: clean.tier,
        holder: clean.holder,
        organization: clean.organization,
        email: clean.email,
        seats: clean.seats,
        issued_at: clean.issued_at,
        expires_at: clean.expires_at,
        expired,
        features: clean.features,
    })
}

fn validate_account(input: AccountProfile) -> Result<AccountProfile, String> {
    let organization = clean_inline(&input.organization);
    if organization.chars().count() > 80 {
        return Err("Organization name should be 80 characters or fewer.".into());
    }
    let email = clean_inline(&input.email);
    if email.chars().count() > 120 {
        return Err("Contact email should be 120 characters or fewer.".into());
    }
    if !email.is_empty() && (!email.contains('@') || !email.contains('.')) {
        return Err("Enter a valid contact email or leave it blank.".into());
    }
    Ok(AccountProfile {
        organization,
        email,
    })
}

fn ensure_install_id(mem: &mut nexonic_memory_engine::persist::PersistentMemory) -> String {
    let existing: String = load_kv(mem, INSTALL_ID_KEY);
    if existing.starts_with("NX-INST-") && existing.len() == 17 {
        return existing;
    }
    let mut bytes = [0u8; 4];
    let _ = SystemRandom::new().fill(&mut bytes);
    let id = format!(
        "NX-INST-{:02X}{:02X}-{:02X}{:02X}",
        bytes[0], bytes[1], bytes[2], bytes[3]
    );
    let _ = store_kv(mem, INSTALL_ID_KEY, &id);
    id
}

fn plan_features(active: LicenseTier) -> Vec<PlanFeature> {
    let commercial = active != LicenseTier::Community;
    let team = matches!(active, LicenseTier::Team | LicenseTier::Enterprise);
    let enterprise = active == LicenseTier::Enterprise;
    vec![
        PlanFeature {
            id: "local-core".into(),
            label: "Your personal assistant, Qwen3.5 2B & E5 semantic recall (local)".into(),
            unlocked: true,
        },
        PlanFeature {
            id: "privacy-vault".into(),
            label: "Encrypted SQLite memory & system credential vault storage".into(),
            unlocked: true,
        },
        PlanFeature {
            id: "multimodal-tools".into(),
            label: "Voice, awareness, Ambient & Computer Control workflows".into(),
            unlocked: true,
        },
        PlanFeature {
            id: "commercial-rights".into(),
            label: "Commercial deployment licence (non-AGPL exemption)".into(),
            unlocked: commercial,
        },
        PlanFeature {
            id: "team-seats".into(),
            label: "Multi-seat team allocation & organization attribution".into(),
            unlocked: team,
        },
        PlanFeature {
            id: "enterprise-policy".into(),
            label: "Enterprise policy & evaluation bundle export".into(),
            unlocked: enterprise,
        },
    ]
}

pub fn build_status_with_key(
    mem: &mut nexonic_memory_engine::persist::PersistentMemory,
    public_key: &[u8; 32],
    now: u64,
) -> LicensingStatus {
    let install_id = ensure_install_id(mem);
    let account: AccountProfile = load_kv(mem, LICENSE_ACCOUNT_KEY);
    let token: String = load_kv(mem, LICENSE_TOKEN_KEY);

    if token.trim().is_empty() {
        return LicensingStatus {
            install_id,
            active_tier: LicenseTier::Community,
            source_license: LicenseTier::Community.source_license().into(),
            state: "community".into(),
            license: None,
            account,
            seats: 1,
            features: plan_features(LicenseTier::Community),
            verify_error: None,
        };
    }

    match verify_token_with_key(&token, public_key, now) {
        Ok(view) if view.expired => LicensingStatus {
            install_id,
            active_tier: LicenseTier::Community,
            source_license: LicenseTier::Community.source_license().into(),
            state: "expired".into(),
            seats: 1,
            features: plan_features(LicenseTier::Community),
            license: Some(view),
            account,
            verify_error: Some(
                "Commercial licence expired; reverted to AGPL-3.0 Community.".into(),
            ),
        },
        Ok(view) => {
            let tier = view.tier;
            let seats = view.seats;
            LicensingStatus {
                install_id,
                active_tier: tier,
                source_license: tier.source_license().into(),
                state: "active".into(),
                seats,
                features: plan_features(tier),
                license: Some(view),
                account,
                verify_error: None,
            }
        }
        Err(err) => LicensingStatus {
            install_id,
            active_tier: LicenseTier::Community,
            source_license: LicenseTier::Community.source_license().into(),
            state: "invalid".into(),
            license: None,
            account,
            seats: 1,
            features: plan_features(LicenseTier::Community),
            verify_error: Some(err),
        },
    }
}

pub fn activate_with_key(
    mem: &mut nexonic_memory_engine::persist::PersistentMemory,
    raw_key: &str,
    public_key: &[u8; 32],
    now: u64,
) -> Result<LicensingStatus, String> {
    let view = verify_token_with_key(raw_key, public_key, now)?;
    if view.expired {
        return Err("This license key has already expired.".into());
    }
    let clean_key = raw_key.trim().to_string();
    store_kv(mem, LICENSE_TOKEN_KEY, &clean_key)?;
    Ok(build_status_with_key(mem, public_key, now))
}

#[tauri::command]
/// Returns the verified offline license status, local account profile, and installation fingerprint.
pub fn licensing_status(state: State<'_, AppState>) -> Result<LicensingStatus, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    Ok(build_status_with_key(
        &mut m,
        &default_public_key(),
        now_secs(),
    ))
}

#[tauri::command]
/// Saves local organization and contact email metadata in encrypted SQLite.
pub fn licensing_save_account(
    state: State<'_, AppState>,
    account: AccountProfile,
) -> Result<LicensingStatus, String> {
    let clean = validate_account(account)?;
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    store_kv(&mut m, LICENSE_ACCOUNT_KEY, &clean)?;
    Ok(build_status_with_key(
        &mut m,
        &default_public_key(),
        now_secs(),
    ))
}

#[tauri::command]
/// Verifies and stores a signed offline commercial license key (`NX1.<payload>.<sig>`).
pub fn licensing_activate(
    state: State<'_, AppState>,
    key: String,
) -> Result<LicensingStatus, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    activate_with_key(&mut m, &key, &default_public_key(), now_secs())
}

#[tauri::command]
/// Removes any stored commercial license key and returns to AGPL-3.0 Community edition.
pub fn licensing_clear(state: State<'_, AppState>) -> Result<LicensingStatus, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    store_kv(&mut m, LICENSE_TOKEN_KEY, &String::new())?;
    Ok(build_status_with_key(
        &mut m,
        &default_public_key(),
        now_secs(),
    ))
}

#[tauri::command]
/// Exports a secret-free JSON compliance and license diagnostic summary.
pub fn licensing_export_bundle(state: State<'_, AppState>) -> Result<String, String> {
    let mut m = state.memory.lock().map_err(|e| e.to_string())?;
    let status = build_status_with_key(&mut m, &default_public_key(), now_secs());
    serde_json::to_string_pretty(&status).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn ephemeral_keypair() -> (Ed25519KeyPair, [u8; 32]) {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let mut pub_bytes = [0u8; 32];
        pub_bytes.copy_from_slice(pair.public_key().as_ref());
        (pair, pub_bytes)
    }

    fn sign_payload(pair: &Ed25519KeyPair, payload: &LicensePayload) -> String {
        let json = serde_json::to_vec(payload).unwrap();
        let payload_b64 = b64url_encode(&json);
        let msg = format!("NX1.{payload_b64}");
        let sig = pair.sign(msg.as_bytes());
        format!("{msg}.{}", b64url_encode(sig.as_ref()))
    }

    #[test]
    fn base64url_roundtrip_and_invalid_chars() {
        for sample in [
            b"".as_slice(),
            b"a",
            b"ab",
            b"abc",
            b"nexonic-licensing-test-payload-0123456789",
        ] {
            let encoded = b64url_encode(sample);
            let decoded = b64url_decode(&encoded).unwrap();
            assert_eq!(decoded, sample);
        }
        assert!(b64url_decode("bad!char").is_err());
        assert!(b64url_decode("a").is_err());
    }

    #[test]
    fn valid_signed_token_verifies_and_grants_entitlements() {
        let (pair, pub_bytes) = ephemeral_keypair();
        let payload = LicensePayload {
            key_id: "NX-2026-TEAM-01".into(),
            tier: LicenseTier::Team,
            holder: "Islamabad Studio".into(),
            organization: "Nexonic Partners".into(),
            email: "ops@example.com".into(),
            seats: 5,
            issued_at: 1_700_000_000,
            expires_at: Some(1_900_000_000),
            features: vec!["commercial-rights".into(), "team-seats".into()],
        };
        let token = sign_payload(&pair, &payload);
        let state = AppState::in_memory_for_tests().unwrap();
        let mut mem = state.memory.lock().unwrap();
        let status = activate_with_key(&mut mem, &token, &pub_bytes, 1_800_000_000).unwrap();

        assert_eq!(status.state, "active");
        assert_eq!(status.active_tier, LicenseTier::Team);
        assert_eq!(status.source_license, "Commercial");
        assert_eq!(status.seats, 5);
        assert!(status
            .features
            .iter()
            .any(|f| f.id == "team-seats" && f.unlocked));
        assert!(!status
            .features
            .iter()
            .any(|f| f.id == "enterprise-policy" && f.unlocked));
    }

    #[test]
    fn tampered_payload_or_wrong_key_is_rejected() {
        let (pair, pub_bytes) = ephemeral_keypair();
        let (_, other_pub) = ephemeral_keypair();
        let token = sign_payload(
            &pair,
            &LicensePayload {
                key_id: "NX-2026-PRO-02".into(),
                tier: LicenseTier::Pro,
                holder: "Developer".into(),
                organization: String::new(),
                email: String::new(),
                seats: 1,
                issued_at: 1_700_000_000,
                expires_at: None,
                features: vec![],
            },
        );
        let mut tampered = token.clone();
        tampered.replace_range(5..6, if &token[5..6] == "A" { "B" } else { "A" });
        assert!(verify_token_with_key(&tampered, &pub_bytes, 1_800_000_000).is_err());
        assert!(verify_token_with_key(&token, &other_pub, 1_800_000_000).is_err());
    }

    #[test]
    fn expired_license_falls_back_to_community_agpl() {
        let (pair, pub_bytes) = ephemeral_keypair();
        let token = sign_payload(
            &pair,
            &LicensePayload {
                key_id: "NX-2026-ENT-03".into(),
                tier: LicenseTier::Enterprise,
                holder: "Enterprise Org".into(),
                organization: "Acme".into(),
                email: String::new(),
                seats: 25,
                issued_at: 1_700_000_000,
                expires_at: Some(1_750_000_000),
                features: vec![],
            },
        );
        let state = AppState::in_memory_for_tests().unwrap();
        let mut mem = state.memory.lock().unwrap();

        // Activation of an already-expired key is refused.
        assert!(activate_with_key(&mut mem, &token, &pub_bytes, 1_800_000_000).is_err());

        // Previously stored key that passes its expiry gracefully reverts to AGPL-3.0 Community.
        activate_with_key(&mut mem, &token, &pub_bytes, 1_710_000_000).unwrap();
        let expired_view = build_status_with_key(&mut mem, &pub_bytes, 1_800_000_000);
        assert_eq!(expired_view.state, "expired");
        assert_eq!(expired_view.active_tier, LicenseTier::Community);
        assert_eq!(expired_view.source_license, "AGPL-3.0-only");
        assert_eq!(expired_view.seats, 1);
    }

    #[test]
    fn account_and_install_id_persist_in_encrypted_memory() {
        let state = AppState::in_memory_for_tests().unwrap();
        let mut mem = state.memory.lock().unwrap();
        let clean = validate_account(AccountProfile {
            organization: "  Nexonic Lab  ".into(),
            email: "team@nexonictechnologies.com".into(),
        })
        .unwrap();
        store_kv(&mut mem, LICENSE_ACCOUNT_KEY, &clean).unwrap();

        let status = build_status_with_key(&mut mem, &default_public_key(), 1_800_000_000);
        assert!(status.install_id.starts_with("NX-INST-"));
        assert_eq!(status.install_id.len(), 17);
        assert_eq!(status.account.organization, "Nexonic Lab");
        assert_eq!(status.account.email, "team@nexonictechnologies.com");
        assert!(validate_account(AccountProfile {
            organization: "Test".into(),
            email: "not-an-email".into(),
        })
        .is_err());
    }
}
