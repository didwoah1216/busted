use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use base64::{engine::general_purpose, Engine as _};
use chrono::Utc;
use hmac::{Hmac, Mac};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::error::{AppError, AppResult};

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: i64,
    pub exp: usize,
}

pub fn issue_token(user_id: i64, secret: &str) -> AppResult<String> {
    let exp = (Utc::now() + chrono::Duration::days(7)).timestamp() as usize;
    let claims = Claims { sub: user_id, exp };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| {
        tracing::error!(error = %e, "JWT encode failed");
        AppError::internal("토큰 발급에 실패했습니다")
    })
}

pub fn verify_token(token: &str, secret: &str) -> AppResult<Claims> {
    let data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|_| AppError::unauthorized("로그인이 필요하거나 토큰이 만료되었습니다"))?;
    Ok(data.claims)
}

pub fn hash_password(password: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    let argon2 = Argon2::default();
    argon2
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| {
            tracing::error!(error = %e, "Password hash failed");
            AppError::internal("비밀번호 처리에 실패했습니다")
        })
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// OAuth state 서명: base64url(team_id.user_id.exp).hex(HMAC-SHA256(secret, 앞부분)) — 유효시간 24시간(방장 공유 지원)
pub fn sign_oauth_state(team_id: i64, user_id: i64, secret: &str) -> AppResult<String> {
    let exp = (Utc::now() + chrono::Duration::hours(24)).timestamp();
    let payload_raw = format!("{team_id}.{user_id}.{exp}");
    let payload_b64 = general_purpose::URL_SAFE_NO_PAD.encode(payload_raw.as_bytes());
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.as_bytes())
        .map_err(|_| AppError::internal("STATE_SECRET 설정 오류"))?;
    mac.update(payload_b64.as_bytes());
    let sig = hex::encode(mac.finalize().into_bytes());
    Ok(format!("{payload_b64}.{sig}"))
}

/// OAuth state 검증 → (team_id, user_id)
pub fn verify_oauth_state(state: &str, secret: &str) -> Result<(i64, i64), &'static str> {
    let (payload_b64, sig_hex) = state.split_once('.').ok_or("state")?;
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.as_bytes()).map_err(|_| "state")?;
    mac.update(payload_b64.as_bytes());
    let sig_bytes = hex::decode(sig_hex).map_err(|_| "state")?;
    mac.verify_slice(&sig_bytes).map_err(|_| "state")?;

    let payload_bytes = general_purpose::URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| "state")?;
    let payload_str = String::from_utf8(payload_bytes).map_err(|_| "state")?;
    let mut parts = payload_str.split('.');
    let team_id: i64 = parts.next().ok_or("state")?.parse().map_err(|_| "state")?;
    let user_id: i64 = parts.next().ok_or("state")?.parse().map_err(|_| "state")?;
    let exp: i64 = parts.next().ok_or("state")?.parse().map_err(|_| "state")?;
    if Utc::now().timestamp() > exp {
        return Err("state");
    }
    Ok((team_id, user_id))
}

/// 카톡 표시이름 해시: HMAC-SHA256(NAME_HASH_SECRET, team_id:이름) 앞 32자(hex)
pub fn hmac_kakao_name(secret: &str, team_id: i64, display_name: &str) -> String {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.as_bytes())
        .expect("HMAC accepts any key length");
    mac.update(format!("{team_id}:{display_name}").as_bytes());
    let full = hex::encode(mac.finalize().into_bytes());
    full[..32].to_string()
}

/// 구글 토큰 AES-256-GCM 암호화 (12바이트 nonce || ciphertext+tag)
pub fn encrypt_token(key_b64: &str, plaintext: &str) -> AppResult<Vec<u8>> {
    let key_bytes = general_purpose::STANDARD
        .decode(key_b64.trim())
        .map_err(|_| AppError::internal("TOKEN_ENC_KEY base64 디코딩 실패"))?;
    if key_bytes.len() != 32 {
        return Err(AppError::internal("TOKEN_ENC_KEY는 32바이트여야 합니다"));
    }
    let cipher = Aes256Gcm::new_from_slice(&key_bytes)
        .map_err(|_| AppError::internal("AES-GCM 키 초기화 실패"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|_| AppError::internal("토큰 암호화 실패"))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// 구글 토큰 AES-256-GCM 복호화
pub fn decrypt_token(key_b64: &str, data: &[u8]) -> AppResult<String> {
    if data.len() <= 12 {
        return Err(AppError::internal("암호화된 토큰 형식이 올바르지 않습니다"));
    }
    let key_bytes = general_purpose::STANDARD
        .decode(key_b64.trim())
        .map_err(|_| AppError::internal("TOKEN_ENC_KEY base64 디코딩 실패"))?;
    if key_bytes.len() != 32 {
        return Err(AppError::internal("TOKEN_ENC_KEY는 32바이트여야 합니다"));
    }
    let cipher = Aes256Gcm::new_from_slice(&key_bytes)
        .map_err(|_| AppError::internal("AES-GCM 키 초기화 실패"))?;
    let nonce = Nonce::from_slice(&data[..12]);
    let pt = cipher
        .decrypt(nonce, &data[12..])
        .map_err(|_| AppError::internal("토큰 복호화 실패"))?;
    String::from_utf8(pt).map_err(|_| AppError::internal("토큰 UTF-8 디코딩 실패"))
}

/// 이름 마스킹: 홍길동 → 홍*동, 홍길 → 홍*
pub fn mask_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    match chars.len() {
        0 => String::new(),
        1 => "*".to_string(),
        2 => format!("{}*", chars[0]),
        n => {
            let mut s = String::new();
            s.push(chars[0]);
            for _ in 0..(n - 2) {
                s.push('*');
            }
            s.push(chars[n - 1]);
            s
        }
    }
}
