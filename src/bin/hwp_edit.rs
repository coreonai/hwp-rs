use axum::{
    body::Body,
    extract::{Multipart, Path, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Json},
    routing::{get, post},
    Router,
};
use futures_util::StreamExt;
use hwp_rs::editor_doc::{editor_doc_to_hwp_doc, hwp_doc_to_editor_doc, EditorDoc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

struct AppState {
    document: Mutex<hwp_rs::model::HwpDocument>,
    input_path: PathBuf,
    title: String,
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: hwp_edit <file.hwp|file.hwpx>");
        std::process::exit(1);
    }

    let path = PathBuf::from(&args[1]);
    if !path.exists() {
        eprintln!("File not found: {}", path.display());
        std::process::exit(1);
    }

    eprintln!("Parsing {}…", path.display());
    let doc = match hwp_rs::parse(&path) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("Failed to parse: {}", e);
            std::process::exit(1);
        }
    };

    let title = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    eprintln!(
        "Loaded: {} sections, {} paragraphs",
        doc.sections.len(),
        doc.sections.iter().map(|s| s.paragraphs.len()).sum::<usize>()
    );

    let state = Arc::new(AppState {
        document: Mutex::new(doc),
        input_path: path,
        title,
    });

    let app = Router::new()
        .route("/", get(index_handler))
        .route("/api/document", get(document_handler))
        .route("/api/image/{id}", get(image_handler))
        .route("/api/image", post(image_upload_handler))
        .route("/api/save", post(save_handler))
        .route("/api/ai/generate", post(ai_generate_handler))
        .route("/api/export/pdf", get(pdf_export_handler))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Failed to bind");
    let addr = listener.local_addr().unwrap();
    let url = format!("http://{}", addr);

    eprintln!("Editor running at {}", url);

    if let Err(e) = open::that(&url) {
        eprintln!("Could not open browser: {}. Open {} manually.", e, url);
    }

    axum::serve(listener, app).await.unwrap();
}

async fn index_handler() -> Html<String> {
    // Dev mode: read from disk for hot-reload; fall back to embedded copy
    let html = std::fs::read_to_string("assets/editor.html")
        .unwrap_or_else(|_| include_str!("../../assets/editor.html").to_string());
    Html(html)
}

async fn document_handler(State(state): State<Arc<AppState>>) -> Json<EditorDoc> {
    let doc = state.document.lock().unwrap();
    Json(hwp_doc_to_editor_doc(&doc, &state.title))
}

async fn image_handler(
    State(state): State<Arc<AppState>>,
    Path(id): Path<u16>,
) -> impl IntoResponse {
    let doc = state.document.lock().unwrap();
    let index = id.saturating_sub(1) as usize;

    if let Some(entry) = doc.bin_data.get(index) {
        let mime = mime_guess::from_path(&entry.name)
            .first_or_octet_stream()
            .to_string();
        let data = entry.data.clone();
        drop(doc);
        (StatusCode::OK, [(header::CONTENT_TYPE, mime)], data).into_response()
    } else {
        drop(doc);
        (StatusCode::NOT_FOUND, "Image not found").into_response()
    }
}

#[derive(Serialize)]
struct ImageUploadResponse {
    bin_data_id: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn image_upload_handler(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> impl IntoResponse {
    let mut file_data: Option<(String, Vec<u8>)> = None;

    while let Ok(Some(field)) = multipart.next_field().await {
        let name = field.name().unwrap_or("").to_string();
        if name == "image" || file_data.is_none() {
            let filename = field
                .file_name()
                .unwrap_or("image.png")
                .to_string();
            match field.bytes().await {
                Ok(bytes) => {
                    file_data = Some((filename, bytes.to_vec()));
                }
                Err(e) => {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(ImageUploadResponse {
                            bin_data_id: 0,
                            error: Some(format!("Failed to read field: {}", e)),
                        }),
                    );
                }
            }
        }
    }

    let (filename, data) = match file_data {
        Some(fd) => fd,
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ImageUploadResponse {
                    bin_data_id: 0,
                    error: Some("No image field found in multipart body".to_string()),
                }),
            );
        }
    };

    let mut doc = state.document.lock().unwrap();
    let new_id = (doc.bin_data.len() + 1) as u16;
    doc.bin_data.push(hwp_rs::model::BinEntry {
        name: filename,
        data,
    });
    drop(doc);

    (
        StatusCode::OK,
        Json(ImageUploadResponse {
            bin_data_id: new_id,
            error: None,
        }),
    )
}

#[derive(Deserialize)]
struct SaveRequest {
    editor_doc: EditorDoc,
}

#[derive(Serialize)]
struct SaveResponse {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn save_handler(
    State(state): State<Arc<AppState>>,
    Json(body): Json<SaveRequest>,
) -> impl IntoResponse {
    let out_path = state.input_path.with_extension("hwpx");

    let result = {
        let original = state.document.lock().unwrap();
        let updated = editor_doc_to_hwp_doc(&body.editor_doc, &original);
        drop(original);

        // Write HWPX
        let file = match std::fs::File::create(&out_path) {
            Ok(f) => f,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(SaveResponse {
                        path: out_path.display().to_string(),
                        error: Some(e.to_string()),
                    }),
                );
            }
        };

        match hwp_rs::hwpx_writer::write_hwpx(&updated, file) {
            Ok(()) => {
                // Update stored document
                *state.document.lock().unwrap() = updated;
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    };

    match result {
        Ok(()) => {
            eprintln!("Saved to {}", out_path.display());
            (
                StatusCode::OK,
                Json(SaveResponse {
                    path: out_path.display().to_string(),
                    error: None,
                }),
            )
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(SaveResponse {
                path: out_path.display().to_string(),
                error: Some(e),
            }),
        ),
    }
}

// ── PDF export ──

async fn pdf_export_handler(
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let doc = state.document.lock().unwrap().clone();
    let tmp = std::env::temp_dir().join(format!("hwp_export_{}.pdf", std::process::id()));

    match hwp_rs::pdf_writer::write_pdf(&doc, &tmp, None, None) {
        Ok(()) => match std::fs::read(&tmp) {
            Ok(data) => {
                std::fs::remove_file(&tmp).ok();
                let filename = state
                    .input_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "document".to_string());
                (
                    StatusCode::OK,
                    [
                        (header::CONTENT_TYPE, "application/pdf".to_string()),
                        (
                            header::CONTENT_DISPOSITION,
                            format!("attachment; filename=\"{}.pdf\"", filename),
                        ),
                    ],
                    data,
                )
                    .into_response()
            }
            Err(e) => {
                std::fs::remove_file(&tmp).ok();
                (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
            }
        },
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

// ── Claude AI integration ──

#[derive(Deserialize)]
struct AiMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct AiRequest {
    /// "aggregate", "report", "market_research", "custom"
    feature: String,
    /// User's additional instructions or topic
    prompt: String,
    /// Document text context (extracted from editor)
    #[serde(default)]
    document_context: String,
    /// Previous conversation messages for follow-up
    #[serde(default)]
    history: Vec<AiMessage>,
}

/// Streams Claude API response back to the client via SSE.
async fn ai_generate_handler(
    Json(body): Json<AiRequest>,
) -> impl IntoResponse {
    let api_key = match std::env::var("ANTHROPIC_API_KEY") {
        Ok(k) if !k.is_empty() => k,
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                [(header::CONTENT_TYPE, "text/event-stream")],
                Body::from("data: {\"error\":\"ANTHROPIC_API_KEY 환경 변수가 설정되지 않았습니다.\"}\n\n"),
            );
        }
    };

    let system_prompt = match body.feature.as_str() {
        "aggregate" => format!(
            "당신은 한국어 문서 작성 전문가입니다. 사용자가 제공한 문서 내용을 바탕으로 자료를 취합하고 정리합니다.\n\
             결과물은 한국어로 작성하며, HWP 문서에 바로 삽입할 수 있도록 깔끔한 형식으로 작성합니다.\n\
             필요시 표, 목록, 소제목 등을 활용하세요.\n\n\
             [현재 문서 내용]\n{}",
            body.document_context
        ),
        "report" => format!(
            "당신은 한국어 공식 보고서 작성 전문가입니다. 사용자의 요청에 따라 체계적인 보고서를 작성합니다.\n\
             보고서 형식: 제목, 개요, 본문 (소제목 포함), 결론 순서로 작성합니다.\n\
             결과물은 한국어로 작성하며, 공식 문서에 적합한 격식체를 사용합니다.\n\n\
             [현재 문서 내용]\n{}",
            body.document_context
        ),
        "market_research" => format!(
            "당신은 한국 정부 과제 및 시장 조사 전문 분석가입니다.\n\
             사용자의 요청에 따라 시장 현황, 경쟁 분석, 시장 규모, 성장 전망, SWOT 분석 등을 포함한 \
             체계적인 시장 조사 보고서를 작성합니다.\n\
             정부 R&D 과제 제안서에 활용할 수 있는 형식으로 작성합니다.\n\
             결과물은 한국어로 작성합니다.\n\n\
             [현재 문서 내용]\n{}",
            body.document_context
        ),
        _ => format!(
            "당신은 한국어 문서 작성 도우미입니다. 사용자의 요청에 맞춰 내용을 작성합니다.\n\
             결과물은 한국어로 작성합니다.\n\n\
             [현재 문서 내용]\n{}",
            body.document_context
        ),
    };

    // Build messages array: history + current prompt
    let mut messages: Vec<serde_json::Value> = body
        .history
        .iter()
        .map(|m| serde_json::json!({ "role": m.role, "content": m.content }))
        .collect();
    messages.push(serde_json::json!({ "role": "user", "content": body.prompt }));

    let request_body = serde_json::json!({
        "model": "claude-sonnet-4-20250514",
        "max_tokens": 4096,
        "stream": true,
        "system": system_prompt,
        "messages": messages
    });

    let client = reqwest::Client::new();
    let api_resp = match client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", &api_key)
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&request_body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            let msg = format!("data: {{\"error\":\"{}\"}}\n\n", e);
            return (
                StatusCode::BAD_GATEWAY,
                [(header::CONTENT_TYPE, "text/event-stream")],
                Body::from(msg),
            );
        }
    };

    if !api_resp.status().is_success() {
        let status = api_resp.status();
        let err_text = api_resp.text().await.unwrap_or_default();
        eprintln!("Claude API error {}: {}", status, err_text);
        let msg = format!(
            "data: {{\"error\":\"Claude API 오류 ({}): {}\"}}\n\n",
            status.as_u16(),
            err_text.replace('"', "'").chars().take(200).collect::<String>()
        );
        return (
            StatusCode::BAD_GATEWAY,
            [(header::CONTENT_TYPE, "text/event-stream")],
            Body::from(msg),
        );
    }

    // Stream the SSE response from Claude API directly to the client
    let stream = api_resp.bytes_stream().map(|chunk| {
        chunk.map(|b| b).map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::Other, e)
        })
    });

    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/event-stream")],
        Body::from_stream(stream),
    )
}
