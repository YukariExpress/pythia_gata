// src/main_tests.rs
// Unit tests for pythia_gata core logic

use super::*;

use std::collections::HashMap;
use std::time::Duration;

use axum::{
    body::{Body, to_bytes},
    http::{Request, header},
};
use teloxide::types::UserId;
use tower::ServiceExt;

fn user(id: u64, language_code: Option<&str>) -> User {
    User {
        id: UserId(id),
        is_bot: false,
        first_name: "Test".to_string(),
        last_name: None,
        username: None,
        language_code: language_code.map(str::to_string),
        is_premium: false,
        added_to_attachment_menu: false,
    }
}

/// Returns the title and the message text of an article.
fn article(result: &InlineQueryResult) -> (&str, &str) {
    let InlineQueryResult::Article(article) = result else {
        panic!("result is not an article");
    };
    let InputMessageContent::Text(content) = &article.input_message_content else {
        panic!("content is not text");
    };
    (&article.title, &content.message_text)
}

#[test]
fn xoroshiro128plus_matches_pure_rand() {
    // Outputs of pure-rand's xoroshiro128plusFromState for the same state.
    let cases: [([u32; 4], [i32; 6]); 2] = [
        (
            [1, 2, 3, 4],
            [6, 33947718, 612440710, -666478458, -1502767918, 1374267293],
        ),
        (
            [0xffffffff, 0x80000000, 0x7fffffff, 0x12345678],
            [
                -1842063752,
                -994858599,
                195349919,
                364935918,
                -1426472104,
                2127890306,
            ],
        ),
    ];

    for (state, expected) in cases {
        let mut rng = Xoroshiro128Plus::from_words(state);
        for (i, v) in expected.into_iter().enumerate() {
            assert_eq!(rng.next(), v as u32, "draw {i} of {state:x?}");
        }
    }
}

#[test]
fn roll_matches_pure_rand() {
    // Outputs of pure-rand's uniformInt for the same draws.
    let mut rng = Xoroshiro128Plus::from_words([1, 2, 3, 4]);
    assert_eq!(rng.roll(8), 6);
    assert_eq!(rng.roll(DIVINATION_TOTAL), 70);
    assert_eq!(rng.roll(3), 0);
    assert_eq!(rng.roll(6), 2);
    assert_eq!(rng.roll(1_000_000), 715730);
}

#[test]
fn pia_prefix_covers_all_rolls() {
    assert_eq!(pia_prefix(0), "Pia!▼(ｏ ‵-′)ノ★ ");
    for r in 1..8 {
        assert_eq!(pia_prefix(r), "Pia!<(=ｏ ‵-′)ノ☆ ");
    }
}

#[test]
fn divinations_keep_the_original_odds() {
    // The omen is out of 16. The intensity of 吉 and 凶 is out of 1024 and
    // follows the binomial coefficients C(10, k).
    let mut expected = HashMap::from([("尚可".to_string(), 2 * 1024)]);
    for omen in ["凶", "吉"] {
        let mut c = 1;
        for (k, intensity) in [
            "极小", "超小", "特小", "甚小", "小", "", "大", "甚大", "特大", "超大", "极大",
        ]
        .into_iter()
        .enumerate()
        {
            let k = k as u32;
            expected.insert(format!("{intensity}{omen}"), 7 * c);
            c = c * (10 - k) / (k + 1);
        }
    }

    let mut counts = HashMap::new();
    for r in 0..DIVINATION_TOTAL {
        *counts.entry(divination(r).to_string()).or_insert(0) += 1;
    }
    assert_eq!(counts, expected);
}

#[test]
fn divination_limits() {
    for (roll, expected) in [
        (0, "极小凶"),
        (6, "极小凶"),
        (7, "超小凶"),
        (7167, "极大凶"),
        (7168, "尚可"),
        (9215, "尚可"),
        (9216, "极小吉"),
        (16383, "极大吉"),
    ] {
        assert_eq!(divination(roll), expected, "roll {roll}");
    }
}

#[test]
#[should_panic(expected = "out of range")]
fn divination_rejects_large_rolls() {
    divination(DIVINATION_TOTAL);
}

#[test]
fn divine_title_looks_up_subtags() {
    for (locale, expected) in [
        ("zh", "求签"),
        ("ZH", "求签"),
        ("zh-hans", "求签"),
        ("zh-hant", "求籤"),
        ("zh-Hant-TW", "求籤"),
        ("sr-latn", "Proricanje"),
        ("sr-cyrl", "Прорицање"),
        ("ja", "おみくじ"),
        ("pt-br", "Adivinhação"),
        ("nb", "Spådom"),
        ("en-US", "Divination"),
        ("xx", "Divination"),
        ("", "Divination"),
    ] {
        assert_eq!(divine_title(locale), expected, "locale {locale:?}");
    }
}

#[test]
fn results_match_pgb_js() {
    // Results of pgb.js's buildInlineQueryResults for the same input.
    const DOG: &str = "Pia!▼(ｏ ‵-′)ノ★ ";
    const CAT: &str = "Pia!<(=ｏ ‵-′)ノ☆ ";
    let t = 1796428800000;
    for (id, query, locale, now, title, result, prefix) in [
        (42, "问题", Some("zh"), t, "求签", "凶", CAT),
        (42, "问题", Some(""), t, "求签", "凶", CAT),
        (42, "问题", None, t, "求签", "凶", CAT),
        (42, "hello", Some("en"), t, "Divination", "小凶", CAT),
        (42, "", Some("zh"), t, "求签", "小凶", DOG),
        // The last millisecond of the window and the first of the next one.
        (42, "问题", Some("zh"), t + 1_799_999, "求签", "凶", CAT),
        (42, "问题", Some("zh"), t + 1_800_000, "求签", "小凶", CAT),
        (
            123456789,
            "明天会下雨吗",
            Some("zh-hans"),
            t,
            "求签",
            "特大凶",
            DOG,
        ),
        (7, "🐱", Some("ja"), 1700000000000, "おみくじ", "吉", DOG),
        (
            9007199254740991,
            "x",
            Some("ZH-HANT"),
            t,
            "求籤",
            "甚小吉",
            DOG,
        ),
    ] {
        let now = UNIX_EPOCH + Duration::from_millis(now);
        let results = build_inline_query_results(&user(id, locale), query, now);
        assert_eq!(
            results.iter().map(article).collect::<Vec<_>>(),
            [
                (title, format!("所求事项: {query}\n结果: {result}").as_str()),
                ("Pia", format!("{prefix}{query}").as_str()),
            ],
            "user {id}, query {query:?}, locale {locale:?}"
        );
    }
}

const SECRET: &str = "s3cret";

const INLINE_QUERY: &str = r#"{
    "update_id": 1,
    "inline_query": {
        "id": "abc",
        "from": {
            "id": 42,
            "is_bot": false,
            "first_name": "Test",
            "language_code": "en"
        },
        "query": "hello",
        "offset": ""
    }
}"#;

/// Sends a request to a webhook that expects `expected_secret`.
async fn send(
    expected_secret: &str,
    method: &str,
    path: &str,
    secret: Option<&str>,
    body: impl Into<Body>,
) -> Response {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(secret) = secret {
        request = request.header("X-Telegram-Bot-Api-Secret-Token", secret);
    }
    webhook(expected_secret)
        .oneshot(request.body(body.into()).unwrap())
        .await
        .unwrap()
}

async fn post(body: impl Into<Body>) -> Response {
    send(SECRET, "POST", "/", Some(SECRET), body).await
}

async fn body(response: Response) -> Vec<u8> {
    to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test]
async fn webhook_answers_inline_queries() {
    for path in ["/", "/any/path"] {
        let response = send(SECRET, "POST", path, Some(SECRET), INLINE_QUERY).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");

        let mut answer: Value = serde_json::from_slice(&body(response).await).unwrap();
        // The texts depend on the time of the request.
        for result in answer["results"].as_array_mut().unwrap() {
            let content = result["input_message_content"].as_object_mut().unwrap();
            let text = content.remove("message_text").unwrap();
            assert!(text.as_str().unwrap().contains("hello"));
            assert!(content.is_empty(), "unexpected fields: {content:?}");
        }
        assert_eq!(
            answer,
            json!({
                "method": "answerInlineQuery",
                "inline_query_id": "abc",
                "results": [
                    {
                        "type": "article",
                        "id": "divine",
                        "title": "Divination",
                        "input_message_content": {},
                    },
                    {
                        "type": "article",
                        "id": "pia",
                        "title": "Pia",
                        "input_message_content": {},
                    },
                ],
            })
        );
    }
}

#[tokio::test]
async fn webhook_ignores_other_updates() {
    for update in [
        r#"{"update_id":2,"message":{}}"#,
        r#"{"update_id":2}"#,
        "{}",
    ] {
        let response = post(update).await;
        assert_eq!(response.status(), StatusCode::OK, "update {update}");
        assert!(body(response).await.is_empty(), "update {update}");
    }
}

#[tokio::test]
async fn webhook_rejects_other_methods() {
    for method in ["GET", "HEAD", "PUT"] {
        let response = send(SECRET, method, "/", None, "").await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(response.headers()[header::ALLOW], "POST");
    }
}

#[tokio::test]
async fn webhook_rejects_malformed_bodies() {
    for malformed in ["", "{", "not json"] {
        let response = post(malformed).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "body {malformed:?}"
        );
    }
}

#[tokio::test]
async fn webhook_rejects_wrong_secret_tokens() {
    for secret in [None, Some("wrong"), Some("")] {
        // The secret token is checked before the body is parsed.
        for body in [INLINE_QUERY, "{"] {
            let response = send(SECRET, "POST", "/", secret, body).await;
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "secret {secret:?}"
            );
        }
    }
}

#[tokio::test]
async fn webhook_without_secret_token_rejects_everything() {
    for secret in [None, Some("")] {
        let response = send("", "POST", "/", secret, INLINE_QUERY).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
