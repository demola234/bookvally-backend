//! The engine clients against a local stand-in server.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use feat_tts::adapters::{ElevenLabsSynthesizer, OpenAiSpeechSynthesizer};
use feat_tts::application::synthesizer::{SynthesisError, SynthesisVoice, Synthesizer};
use serde_json::Value;

#[derive(Debug, Default, Clone)]
struct Seen {
    path: String,
    query: Vec<(String, String)>,
    auth: Option<String>,
    xi_key: Option<String>,
    body: Value,
}

type Log = Arc<Mutex<Vec<Seen>>>;

async fn serve(status: StatusCode) -> (String, Log) {
    let log: Log = Arc::default();
    let record = move |path: String,
                       State(log): State<Log>,
                       Query(q): Query<Vec<(String, String)>>,
                       h: HeaderMap,
                       Json(body): Json<Value>| async move {
        let header = |n: &str| h.get(n).map(|v| v.to_str().unwrap().to_owned());
        log.lock().unwrap().push(Seen {
            path,
            query: q,
            auth: header("authorization"),
            xi_key: header("xi-api-key"),
            body,
        });
        (
            status,
            if status.is_success() {
                "ID3fakeaudio"
            } else {
                "nope"
            },
        )
    };
    let r1 = record;
    let app = Router::new()
        .route(
            "/v1/text-to-speech/{voice}",
            post(move |Path(v): Path<String>, s, q, h, b| {
                r1(format!("/v1/text-to-speech/{v}"), s, q, h, b)
            }),
        )
        .route(
            "/v1/audio/speech",
            post(move |s, q, h, b| record("/v1/audio/speech".into(), s, q, h, b)),
        )
        .with_state(log.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/"), log)
}

fn voice(model: Option<&str>) -> SynthesisVoice {
    SynthesisVoice {
        provider_voice_id: "abc123".into(),
        model: model.map(Into::into),
    }
}

#[tokio::test]
async fn elevenlabs_request_shape() {
    let (url, log) = serve(StatusCode::OK).await;
    let s = ElevenLabsSynthesizer::new(&url, "secret", "eleven_flash_v2_5", "mp3_44100_64");

    let audio = s.synthesize(&voice(None), "Hello there.").await.unwrap();
    assert_eq!(audio.bytes, b"ID3fakeaudio");
    assert_eq!((audio.content_type, audio.extension), ("audio/mpeg", "mp3"));
    s.synthesize(&voice(Some("eleven_multilingual_v2")), "Hi.")
        .await
        .unwrap();

    let seen = log.lock().unwrap().clone();
    assert_eq!(seen[0].path, "/v1/text-to-speech/abc123");
    assert_eq!(
        seen[0].query,
        [("output_format".to_owned(), "mp3_44100_64".to_owned())]
    );
    assert_eq!(seen[0].xi_key.as_deref(), Some("secret"));
    assert_eq!(seen[0].body["text"], "Hello there.");
    assert_eq!(seen[0].body["model_id"], "eleven_flash_v2_5");
    assert_eq!(
        seen[1].body["model_id"], "eleven_multilingual_v2",
        "voice model overrides"
    );
}

#[tokio::test]
async fn openai_speech_request_shape() {
    let (url, log) = serve(StatusCode::OK).await;
    let keyed = OpenAiSpeechSynthesizer::new(&url, Some("k"), "kokoro");
    let open = OpenAiSpeechSynthesizer::new(&url, Some(""), "kokoro");

    keyed.synthesize(&voice(None), "Hello.").await.unwrap();
    open.synthesize(&voice(None), "Hello.").await.unwrap();

    let seen = log.lock().unwrap().clone();
    assert_eq!(seen[0].path, "/v1/audio/speech");
    assert_eq!(seen[0].auth.as_deref(), Some("Bearer k"));
    assert_eq!(seen[1].auth, None, "an empty key sends no auth header");
    assert_eq!(
        seen[0].body,
        serde_json::json!({ "model": "kokoro", "input": "Hello.", "voice": "abc123", "response_format": "mp3" })
    );
}

#[tokio::test]
async fn errors_are_classified() {
    for (status, transient) in [
        (StatusCode::TOO_MANY_REQUESTS, true),
        (StatusCode::BAD_GATEWAY, true),
        (StatusCode::UNAUTHORIZED, true),
        (StatusCode::UNPROCESSABLE_ENTITY, false),
        (StatusCode::BAD_REQUEST, false),
    ] {
        let (url, _) = serve(status).await;
        let err = OpenAiSpeechSynthesizer::new(&url, None, "m")
            .synthesize(&voice(None), "x")
            .await
            .unwrap_err();
        assert_eq!(
            matches!(err, SynthesisError::Transient(_)),
            transient,
            "{status}: {err}"
        );
    }

    // Nothing listening.
    let err = OpenAiSpeechSynthesizer::new("http://127.0.0.1:1", None, "m")
        .synthesize(&voice(None), "x")
        .await
        .unwrap_err();
    assert!(matches!(err, SynthesisError::Transient(_)));
}
