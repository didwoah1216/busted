pub mod extractor;
pub mod jwt;

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use sqlx::Row;

use crate::{
    auth::{
        extractor::AuthUser,
        jwt::{hash_password, issue_token, verify_password},
    },
    error::{AppError, AppResult},
    state::AppState,
};

#[derive(Deserialize)]
struct SignupReq {
    email: String,
    password: String,
    display_name: String,
}

#[derive(Serialize)]
struct SignupRes {
    user_id: i64,
    email: String,
    display_name: String,
}

#[derive(Deserialize)]
struct LoginReq {
    email: String,
    password: String,
}

#[derive(Serialize)]
struct LoginRes {
    user_id: i64,
    display_name: String,
}

#[derive(Serialize)]
struct MeRes {
    user_id: i64,
    email: String,
    display_name: String,
}

async fn signup(
    State(state): State<AppState>,
    Json(req): Json<SignupReq>,
) -> AppResult<(StatusCode, Json<SignupRes>)> {
    let email = req.email.trim().to_lowercase();
    let display_name = req.display_name.trim().to_string();

    if !email.contains('@') || !email.contains('.') || email.len() > 255 {
        return Err(AppError::validation("올바른 이메일 형식이 아닙니다"));
    }
    if req.password.len() < 8 {
        return Err(AppError::validation("비밀번호는 8자 이상이어야 합니다"));
    }
    if display_name.is_empty() || display_name.chars().count() > 50 {
        return Err(AppError::validation("이름은 1~50자로 입력해 주세요"));
    }

    let password_hash = hash_password(&req.password)?;
    let res = sqlx::query(
        "INSERT INTO users (email, display_name, password_hash) VALUES (?, ?, ?)",
    )
    .bind(&email)
    .bind(&display_name)
    .bind(&password_hash)
    .execute(&state.pool)
    .await;

    let result = match res {
        Ok(r) => r,
        Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23000") => {
            return Err(AppError::conflict(
                "CONFLICT",
                "이미 가입된 이메일입니다",
            ));
        }
        Err(e) => return Err(e.into()),
    };

    let user_id = result.last_insert_id() as i64;
    Ok((
        StatusCode::CREATED,
        Json(SignupRes {
            user_id,
            email,
            display_name,
        }),
    ))
}

async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(req): Json<LoginReq>,
) -> AppResult<(CookieJar, Json<LoginRes>)> {
    let email = req.email.trim().to_lowercase();
    let row = sqlx::query(
        "SELECT user_id, display_name, password_hash FROM users WHERE email = ?",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await?;

    let Some(row) = row else {
        return Err(AppError::unauthorized(
            "이메일 또는 비밀번호가 올바르지 않습니다",
        ));
    };

    let user_id: i64 = row.get("user_id");
    let display_name: String = row.get("display_name");
    let password_hash: String = row.get("password_hash");

    if !verify_password(&req.password, &password_hash) {
        return Err(AppError::unauthorized(
            "이메일 또는 비밀번호가 올바르지 않습니다",
        ));
    }

    let token = issue_token(user_id, &state.cfg.jwt_secret)?;
    let is_https = state.cfg.public_base_url.starts_with("https://");
    let mut cookie = Cookie::new("token", token);
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_path("/");
    cookie.set_secure(is_https);

    Ok((
        jar.add(cookie),
        Json(LoginRes {
            user_id,
            display_name,
        }),
    ))
}

async fn logout(State(state): State<AppState>, jar: CookieJar) -> (CookieJar, StatusCode) {
    let is_https = state.cfg.public_base_url.starts_with("https://");
    let mut cookie = Cookie::new("token", "");
    cookie.set_http_only(true);
    cookie.set_same_site(SameSite::Lax);
    cookie.set_path("/");
    cookie.set_secure(is_https);
    (jar.remove(cookie), StatusCode::NO_CONTENT)
}

async fn me(State(state): State<AppState>, auth: AuthUser) -> AppResult<Json<MeRes>> {
    let row = sqlx::query("SELECT user_id, email, display_name FROM users WHERE user_id = ?")
        .bind(auth.user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| AppError::unauthorized("사용자를 찾을 수 없습니다"))?;

    Ok(Json(MeRes {
        user_id: row.get("user_id"),
        email: row.get("email"),
        display_name: row.get("display_name"),
    }))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/signup", post(signup))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .route("/me", get(me))
}
