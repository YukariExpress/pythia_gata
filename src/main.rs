//! Pythia Gata is a Telegram inline bot. It answers each inline query with a
//! divination and a pia (slap).
//!
//! It receives updates through a webhook. The webhook must be registered with
//! the `secret_token` set to `SECRET_TOKEN`. Inline queries are answered in the
//! webhook response. The bot never calls the Bot API and does not need the bot
//! token.
//!
//! The bot reads these environment variables:
//!
//! - `HOST`: the address the bot listens on (default: `0.0.0.0`).
//! - `PORT`: the port the bot listens on (default: `8080`).
//! - `SECRET_TOKEN`: the secret token of the webhook (required).

use std::{
    env,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use teloxide::types::{
    InlineQuery, InlineQueryResult, InlineQueryResultArticle, InputMessageContent,
    InputMessageContentText, Update, UpdateKind, User,
};

/// Length of the window, in seconds, during which the same user asking the
/// same question receives the same answer.
const WINDOW: u64 = 30 * 60;

/// Title of the pia result. It is the same in every language.
const PIA_TITLE: &str = "Pia";

/// Title of the divine result when no language tag matches.
const DEFAULT_DIVINE_TITLE: &str = "Divination";

/// Weights of each divination result out of [`DIVINATION_TOTAL`]. 尚可 has a
/// weight of 2048 (1/8). 吉 and 凶 each total 7168 (7/16). The intensities from
/// 极小 (k = 0) to 极大 (k = 10) split it into 7 * C(10, k).
const DIVINATIONS: [(u32, &str); 23] = [
    (7, "极小凶"),
    (70, "超小凶"),
    (315, "特小凶"),
    (840, "甚小凶"),
    (1470, "小凶"),
    (1764, "凶"),
    (1470, "大凶"),
    (840, "甚大凶"),
    (315, "特大凶"),
    (70, "超大凶"),
    (7, "极大凶"),
    (2048, "尚可"),
    (7, "极小吉"),
    (70, "超小吉"),
    (315, "特小吉"),
    (840, "甚小吉"),
    (1470, "小吉"),
    (1764, "吉"),
    (1470, "大吉"),
    (840, "甚大吉"),
    (315, "特大吉"),
    (70, "超大吉"),
    (7, "极大吉"),
];

/// Sum of the weights of all divination results.
const DIVINATION_TOTAL: u32 = 16384;

/// The xoroshiro128+ generator as pure-rand implements it. Each step returns
/// the low 32 bits of the output.
struct Xoroshiro128Plus {
    s0: u64,
    s1: u64,
}

impl Xoroshiro128Plus {
    /// Creates a generator from four words of state, in the order of
    /// pure-rand's `xoroshiro128plusFromState`.
    fn from_words(words: [u32; 4]) -> Self {
        let [s01, s00, s11, s10] = words.map(u64::from);
        Self {
            s0: s01 << 32 | s00,
            s1: s11 << 32 | s10,
        }
    }

    fn next(&mut self) -> u32 {
        let out = self.s0.wrapping_add(self.s1) as u32;
        let a = self.s0 ^ self.s1;
        self.s0 = self.s0.rotate_left(24) ^ a ^ (a << 16);
        self.s1 = a.rotate_left(37);
        out
    }

    /// Returns a uniform integer in `[0, size)` as pure-rand's `uniformInt`
    /// does. Outputs past the largest multiple of `size` are drawn again.
    fn roll(&mut self, size: u32) -> u32 {
        let size = u64::from(size);
        let limit = (1 << 32) / size * size;
        loop {
            // pure-rand shifts the signed output by 2^31.
            let v = u64::from(self.next() ^ 1 << 31);
            if v < limit {
                return (v % size) as u32;
            }
        }
    }
}

/// Creates a generator from the SHA-256 hash of the user ID, the start of the
/// current window, and the query.
fn new_rng(user_id: u64, query: &str, now: SystemTime) -> Xoroshiro128Plus {
    let now = now
        .duration_since(UNIX_EPOCH)
        .expect("the clock is set before 1970")
        .as_secs();
    let hash = Sha256::new()
        .chain_update(user_id.to_le_bytes())
        .chain_update((now - now % WINDOW).to_le_bytes())
        .chain_update(query)
        .finalize();
    Xoroshiro128Plus::from_words(std::array::from_fn(|i| {
        u32::from_be_bytes(std::array::from_fn(|j| hash[4 * i + j]))
    }))
}

/// Returns the pia prefix for a roll in `[0, 8)`. A dog has a 1 in 8 chance
/// and a cat has a 7 in 8 chance.
fn pia_prefix(roll: u32) -> &'static str {
    match roll {
        0 => "Pia!▼(ｏ ‵-′)ノ★ ",
        _ => "Pia!<(=ｏ ‵-′)ノ☆ ",
    }
}

fn pia(query: &str, rng: &mut Xoroshiro128Plus) -> String {
    format!("{}{query}", pia_prefix(rng.roll(8)))
}

/// Returns the divination result for a roll in `[0, DIVINATION_TOTAL)`. Each
/// result covers as many consecutive rolls as its weight.
fn divination(roll: u32) -> &'static str {
    let mut rest = roll;
    for (weight, result) in DIVINATIONS {
        if rest < weight {
            return result;
        }
        rest -= weight;
    }
    panic!("roll {roll} out of range");
}

fn divine(query: &str, rng: &mut Xoroshiro128Plus) -> String {
    let result = divination(rng.roll(DIVINATION_TOTAL));
    format!("所求事项: {query}\n结果: {result}")
}

/// Returns the localized title of the divine result. Subtags are removed from
/// the end of the language tag until one matches, as in RFC 4647 lookup.
fn divine_title(locale: &str) -> &'static str {
    let locale = locale.to_lowercase();
    let mut tag = locale.as_str();
    loop {
        let title = match tag {
            "be" => "Варажба",
            "ca" => "Endevinació",
            "cs" => "Věštění",
            "de" => "Wahrsagung",
            "en" => "Divination",
            "es" => "Adivinación",
            "fi" => "Ennustus",
            "fr" => "Divination",
            "hr" => "Proricanje",
            "it" => "Divinazione",
            "ja" => "おみくじ",
            "ko" => "점술",
            "la" => "Divinatio",
            "nb" => "Spådom",
            "nl" => "Waarzeggerij",
            "no" => "Spådom",
            "pl" => "Wróżba",
            "pt" => "Adivinhação",
            "ro" => "Divinație",
            "ru" => "Гадание",
            "sr" => "Прорицање",
            "sr-latn" => "Proricanje",
            "uk" => "Ворожіння",
            "zh" => "求签",
            "zh-hant" => "求籤",
            _ => match tag.rsplit_once('-') {
                Some((parent, _)) => {
                    tag = parent;
                    continue;
                }
                None => DEFAULT_DIVINE_TITLE,
            },
        };
        return title;
    }
}

fn article(id: &str, title: &str, text: String) -> InlineQueryResult {
    let content = InputMessageContent::Text(InputMessageContentText::new(text));
    InlineQueryResultArticle::new(id, title, content).into()
}

fn build_inline_query_results(user: &User, query: &str, now: SystemTime) -> Vec<InlineQueryResult> {
    let locale = match user.language_code.as_deref() {
        None | Some("") => "zh",
        Some(locale) => locale,
    };
    let mut rng = new_rng(user.id.0, query, now);
    // The order of the draws decides the answers.
    let divine = divine(query, &mut rng);
    let pia = pia(query, &mut rng);
    vec![
        article("divine", divine_title(locale), divine),
        article("pia", PIA_TITLE, pia),
    ]
}

/// Builds the Bot API call that answers an inline query.
fn answer(query: &InlineQuery) -> Value {
    json!({
        "method": "answerInlineQuery",
        "inline_query_id": query.id,
        "results": build_inline_query_results(&query.from, &query.query, SystemTime::now()),
    })
}

/// Reports whether a request carries the secret token of the webhook. An empty
/// secret token never matches.
fn has_secret_token(headers: &HeaderMap, secret_token: &str) -> bool {
    let got = headers
        .get("X-Telegram-Bot-Api-Secret-Token")
        .map_or(&[][..], |value| value.as_bytes());
    !secret_token.is_empty() && bool::from(got.ct_eq(secret_token.as_bytes()))
}

async fn handle_update(
    State(secret_token): State<Arc<str>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !has_secret_token(&headers, &secret_token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match serde_json::from_slice::<Update>(&body) {
        Ok(Update {
            kind: UpdateKind::InlineQuery(query),
            ..
        }) => Json(answer(&query)).into_response(),
        Ok(_) => StatusCode::OK.into_response(),
        // The body is valid JSON but holds no update that the bot answers.
        Err(error) if error.is_data() => {
            log::warn!("Ignored an unknown update: {error}");
            StatusCode::OK.into_response()
        }
        Err(_) => StatusCode::BAD_REQUEST.into_response(),
    }
}

/// Returns the webhook. It answers on any path and accepts only POST requests.
fn webhook(secret_token: &str) -> Router {
    Router::new()
        .fallback_service(post(handle_update).with_state::<()>(Arc::<str>::from(secret_token)))
}

#[tokio::main]
async fn main() {
    pretty_env_logger::init();

    let secret_token = env::var("SECRET_TOKEN").expect("SECRET_TOKEN must be set");
    let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string());
    let port = env::var("PORT").map_or(8080, |port| {
        port.parse::<u16>().expect("PORT must be a port number")
    });

    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .expect("the address must be free to bind");
    log::info!("Listening on {host}:{port}");

    axum::serve(listener, webhook(&secret_token))
        .with_graceful_shutdown(async {
            tokio::signal::ctrl_c()
                .await
                .expect("the signal handler must be installed");
        })
        .await
        .expect("the server must run");
}

#[cfg(test)]
mod main_tests;
