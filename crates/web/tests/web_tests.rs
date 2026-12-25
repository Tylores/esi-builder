use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use esi_core::{list_pending_reviews, open_in_memory};
use esi_ingest::seed_database;
use esi_web::{AppState, build_router};
use http_body_util::BodyExt;
use tower::ServiceExt;

#[tokio::test]
async fn web_ui_views_approval_search_and_exports() {
    let mut conn = open_in_memory().unwrap();
    seed_database(&mut conn).unwrap();
    let pending_id = list_pending_reviews(&conn, Some("pending")).unwrap()[0].id;

    let app = build_router(AppState::new(conn));

    // 1. Landing page renders Mapping Review with Datastar script & pending proposal
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(body.contains("datastar.js"));
    assert!(body.contains("Pending Review Queue (1 pending)"));
    assert!(body.contains("4. Ingest &amp; Tools"));

    // 2. Approve pending proposal via Datastar SSE POST endpoint
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/proposals/{pending_id}/approve"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("content-type")
            .unwrap()
            .to_str()
            .unwrap(),
        "text/event-stream; charset=utf-8"
    );
    let body = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(body.contains("event: datastar-patch-elements"));
    assert!(body.contains("Approved proposal"));
    assert!(body.contains("ieee2030_5:DERControl"));

    // 3. ESI Lifecycle Builder tab renders all 5 fixed phases
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/views/lifecycle")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    for phase in ["Discovery", "Negotiation", "Dispatch", "Telemetry", "Settlement"] {
        assert!(body.contains(phase), "missing phase {phase}");
    }

    // 4. Normative Query FTS5 endpoint filters by standard & modality
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/views/query/results?q=dispatch&modality=shall")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(body.contains("K01.FR.01"));

    // 5. SSSOM TSV and multi-format OWL exports include newly approved mapping
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/export/sssom.tsv")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let tsv = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(tsv.contains("ieee2030_5:DERControl\tDERControl\tskos:exactMatch\tocpp2_0:ChargingProfile"));

    for (uri, expected) in [
        ("/export/ontology.ttl", "owl:equivalentClass"),
        ("/export/ontology?format=jsonld", "@context"),
        ("/export/ontology?format=ofn", "EquivalentClasses"),
        ("/export/ontology?format=rdfxml", "rdf:RDF"),
        ("/export/ontology?format=mermaid", "classDiagram"),
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "export {uri} failed");
        let text = String::from_utf8(
            resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
        )
        .unwrap();
        assert!(text.contains(expected), "{uri} missing '{expected}'");
    }

    // 6. Tab 4 (Ingest & Tools), NSD lookup API, and agy status API
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/nsd/search?q=MMXU.TotW")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let nsd_json = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(nsd_json.contains("\"ln_class\":\"MMXU\"") && nsd_json.contains("\"do_name\":\"TotW\""));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/agy/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let agy_json = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(agy_json.contains("\"available\""));

    // 7. Ingest NSD via POST /ingest/nsd and verify entities lookup API
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/ingest/nsd")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(body.contains("Ingested 4 IEC 61850 NSD file(s)"));

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/entities?standard_id=iec_61850")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let entities_json = String::from_utf8(
        resp.into_body().collect().await.unwrap().to_bytes().to_vec(),
    )
    .unwrap();
    assert!(entities_json.contains("iec61850:DGEN"));
}
