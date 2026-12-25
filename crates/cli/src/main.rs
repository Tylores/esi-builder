use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use esi_core::{
    AgyRunConfig, ClauseSearchFilter, NewStandard, OntologyFormat, StageProposalInput,
    export_ontology, export_owl_turtle, export_sssom_tsv, list_agy_models, open_db,
    run_agy_and_stage, search_clauses, stage_proposal,
};
use esi_ingest::{
    SchemaFormat, default_nsd_paths, ingest_iec61850_nsd, ingest_pdf_file,
    ingest_supporting_schema, load_nsd_from_dir, seed_database,
};

#[derive(Debug, Parser)]
#[command(
    name = "esi-ws",
    version,
    about = "ESI Ontology Workstation CLI — standard-agnostic indexing, SSSOM/OWL curation, and normative query"
)]
struct Cli {
    /// Path to the local SQLite workstation database.
    #[arg(long, global = true, default_value = "workstation.db")]
    db: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Initialize the SQLite database schema (and optionally load sample seed data).
    Init {
        /// Populate Milestone 1 sample standards, clauses, grid service, and a pending proposal.
        #[arg(long)]
        seed: bool,
    },

    /// Start the local Axum + Datastar workstation web UI.
    Serve {
        /// Socket address to bind (e.g. 127.0.0.1:3000).
        #[arg(long, default_value = "127.0.0.1:3000")]
        bind: SocketAddr,
    },

    /// Search normative clauses via SQLite FTS5 with optional standard and modality filters.
    Query {
        /// FTS5 query string (omit or pass empty string to list by filters only).
        #[arg(default_value = "")]
        query: String,

        /// Filter by registered standard_id (e.g. ieee_2030_5, ocpp_2_0).
        #[arg(long)]
        standard: Option<String>,

        /// Filter by normative modality (shall, should, may, informative).
        #[arg(long)]
        modality: Option<String>,

        /// Maximum number of results to return.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },

    /// Stage an agent proposal in `pending_review` (approval-gated; never mutates live tables).
    Propose {
        /// Proposal type: mapping_create, mapping_update, mapping_reject, phase_binding, or clause_impact.
        #[arg(long = "type")]
        proposal_type: String,

        /// Target live table (inferred from --type if omitted).
        #[arg(long)]
        target_table: Option<String>,

        /// Optional target row ID (for mapping_update / mapping_reject).
        #[arg(long)]
        target_id: Option<String>,

        /// JSON payload string matching the proposal schema.
        #[arg(long)]
        payload: String,

        /// Human-readable rationale explaining the proposal.
        #[arg(long)]
        rationale: String,

        /// Proposer identifier.
        #[arg(long, default_value = "agent:agy")]
        proposed_by: String,
    },

    /// Export approved cross-standard mappings in SSSOM TSV format.
    ExportSssom {
        /// Optional output file path (writes to stdout if omitted).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Export registered entities, approved mappings, and ESI lifecycle links as OWL 2.0 Turtle (.ttl).
    ExportTtl {
        /// Optional output file path (writes to stdout if omitted).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Export the workstation OWL 2.0 ontology in Turtle, JSON-LD, OFN, RDF/XML, or Mermaid.
    ExportOwl {
        /// Output format: turtle, jsonld, ofn, rdfxml, or mermaid.
        #[arg(long, default_value = "turtle")]
        format: String,

        /// Optional output file path (writes to stdout if omitted).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },

    /// Ingest official IEC 61850 NSD XML files (7-2, 7-3, 7-4, 7-420) into SQLite.
    IngestNsd {
        /// Directory containing IEC_61850-*.nsd files.
        #[arg(long, default_value = "data")]
        dir: PathBuf,
    },

    /// Ingest supporting schema files (XSD, JSON Schema, NSD, JSON Model) into SQLite.
    IngestSchema {
        #[arg(long)]
        standard_id: String,
        #[arg(long)]
        curie_prefix: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "1.0")]
        version: String,
        #[arg(long)]
        namespace_iri: String,
        #[arg(long, default_value = "auto")]
        format: String,
        /// One or more schema file or directory paths.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },

    /// Ingest a standard specification PDF using two-level structural indexing (blocks + clauses + FTS5).
    IngestPdf {
        #[arg(long)]
        standard_id: String,
        #[arg(long)]
        curie_prefix: String,
        #[arg(long)]
        title: String,
        #[arg(long, default_value = "1.0")]
        version: String,
        #[arg(long)]
        namespace_iri: String,
        /// Path to the local PDF file.
        path: PathBuf,
    },

    /// Read-only lookup of resolved IEC 61850 NSD LN/DO/CDC/enumeration paths.
    NsdLookup {
        /// Query string (e.g. DGEN.WMax, MMXU, FSCH.SchdSt, ScheduleStateKind).
        query: String,
        /// Directory containing IEC_61850-*.nsd files.
        #[arg(long, default_value = "data")]
        dir: PathBuf,
        /// Maximum matches per category.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },

    /// Check `agy` CLI availability and list available models.
    AgyStatus,

    /// Run headless `agy` in strict read-only mode and stage proposals into `pending_review`.
    AgyPropose {
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value = "")]
        extra_args: String,
        #[arg(long)]
        skill: Option<PathBuf>,
        #[arg(long, default_value = "")]
        query: String,
        #[arg(long)]
        standard: Option<String>,
        #[arg(long)]
        modality: Option<String>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Err(err) = run(cli).await {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match cli.command {
        Commands::Init { seed } => {
            let mut conn = open_db(&cli.db)?;
            println!("Initialized database at {}", cli.db.display());
            if seed {
                let summary = seed_database(&mut conn)?;
                println!(
                    "Seeded {} standards, {} clauses, {} entities, {} grid service(s), and {} new pending proposal(s).",
                    summary.standards,
                    summary.clauses,
                    summary.entities,
                    summary.grid_services,
                    summary.pending_proposals_created
                );
            }
        }

        Commands::Serve { bind } => {
            esi_web::serve(&cli.db, bind).await?;
        }

        Commands::Query {
            query,
            standard,
            modality,
            limit,
        } => {
            let conn = open_db(&cli.db)?;
            let results = search_clauses(
                &conn,
                &ClauseSearchFilter {
                    query,
                    standard_id: standard,
                    modality,
                    limit: Some(limit),
                },
            )?;
            if results.is_empty() {
                println!("No matching clauses found.");
            } else {
                for r in results {
                    let c = r.clause;
                    let page = c.page_num.map(|p| format!(" (p.{p})")).unwrap_or_default();
                    println!(
                        "[{}] {} §{}{} :: {}",
                        c.modality.to_uppercase(),
                        c.standard_id,
                        c.section_ref,
                        page,
                        r.snippet
                    );
                }
            }
        }

        Commands::Propose {
            proposal_type,
            target_table,
            target_id,
            payload,
            rationale,
            proposed_by,
        } => {
            let conn = open_db(&cli.db)?;
            let inferred_table = target_table.unwrap_or_else(|| match proposal_type.as_str() {
                "mapping_create" | "mapping_update" | "mapping_reject" => "mappings".to_string(),
                "phase_binding" => "esi_phase_bindings".to_string(),
                "clause_impact" => "clause_impacts".to_string(),
                _ => "mappings".to_string(),
            });
            let id = stage_proposal(
                &conn,
                &StageProposalInput {
                    proposal_type,
                    target_table: inferred_table,
                    target_id,
                    payload_json: payload,
                    rationale,
                    proposed_by,
                },
            )?;
            println!("Staged proposal #{id} in pending_review.");
        }

        Commands::ExportSssom { output } => {
            let conn = open_db(&cli.db)?;
            let tsv = export_sssom_tsv(&conn)?;
            write_or_print(output, &tsv)?;
        }

        Commands::ExportTtl { output } => {
            let conn = open_db(&cli.db)?;
            let ttl = export_owl_turtle(&conn)?;
            write_or_print(output, &ttl)?;
        }

        Commands::ExportOwl { format, output } => {
            let fmt = match format.trim().to_ascii_lowercase().as_str() {
                "turtle" | "ttl" => OntologyFormat::Turtle,
                "jsonld" | "json-ld" => OntologyFormat::JsonLd,
                "ofn" => OntologyFormat::Ofn,
                "rdfxml" | "rdf" | "xml" => OntologyFormat::RdfXml,
                "mermaid" | "mmd" => OntologyFormat::Mermaid,
                other => return Err(format!("Unsupported OWL format '{other}'").into()),
            };
            let conn = open_db(&cli.db)?;
            let content = export_ontology(&conn, fmt)?;
            write_or_print(output, &content)?;
        }

        Commands::IngestNsd { dir } => {
            let mut conn = open_db(&cli.db)?;
            let paths = default_nsd_paths(&dir);
            let (report, _nsd) = ingest_iec61850_nsd(&mut conn, &paths)?;
            println!(
                "Ingested {} NSD file(s) under '{}': {} LN classes, {} resolved DOs, {} CDCs, {} enums.",
                report.files_loaded,
                report.standard_id,
                report.ln_classes_upserted,
                report.data_objects_upserted,
                report.cdcs_upserted,
                report.enumerations_upserted
            );
        }

        Commands::IngestSchema {
            standard_id,
            curie_prefix,
            title,
            version,
            namespace_iri,
            format,
            paths,
        } => {
            let mut conn = open_db(&cli.db)?;
            let fmt = match format.trim().to_ascii_lowercase().as_str() {
                "xsd" => SchemaFormat::Xsd,
                "nsd" => SchemaFormat::Nsd,
                "json_schema" | "jsonschema" => SchemaFormat::JsonSchema,
                "json_model" | "jsonmodel" => SchemaFormat::JsonModel,
                _ => SchemaFormat::Auto,
            };
            let standard = NewStandard {
                id: standard_id,
                curie_prefix,
                title,
                version,
                namespace_iri,
            };
            let report = ingest_supporting_schema(&mut conn, &standard, &paths, fmt)?;
            println!(
                "Ingested {} schema source(s) for '{}': {} classes, {} properties, {} enums.",
                report.sources_loaded,
                report.standard_id,
                report.classes_upserted,
                report.properties_upserted,
                report.enumerations_upserted
            );
        }

        Commands::IngestPdf {
            standard_id,
            curie_prefix,
            title,
            version,
            namespace_iri,
            path,
        } => {
            let mut conn = open_db(&cli.db)?;
            let standard = NewStandard {
                id: standard_id,
                curie_prefix,
                title,
                version,
                namespace_iri,
            };
            let report = ingest_pdf_file(&mut conn, &standard, &path)?;
            println!(
                "Indexed PDF '{}' ({} pages) for '{}': {} blocks, {} clauses, {} mentions.",
                report.filename,
                report.page_count,
                report.standard_id,
                report.blocks_inserted,
                report.clauses_inserted,
                report.mentions_inserted
            );
        }

        Commands::NsdLookup { query, dir, limit } => {
            let nsd = load_nsd_from_dir(&dir)?;
            let res = nsd.search(&query, limit);
            println!(
                "NSD lookup for '{}': {} LN(s), {} DO(s), {} enum(s)",
                res.query,
                res.ln_matches.len(),
                res.do_matches.len(),
                res.enum_matches.len()
            );
            for d in res.do_matches {
                let inh = if d.inherited { " [inherited]" } else { "" };
                let ut = d
                    .underlying_type
                    .as_deref()
                    .map(|u| format!(" ({u})"))
                    .unwrap_or_default();
                println!(
                    "  {}.{} : {}{}{} [{}]",
                    d.ln_class, d.do_name, d.cdc_type, ut, inh, d.do_source_file
                );
            }
            for en in res.enum_matches.iter().take(5) {
                let lits: Vec<String> = en
                    .literals
                    .iter()
                    .take(8)
                    .map(|l| format!("{}={}", l.value, l.name))
                    .collect();
                println!("  Enum {} [{}]: {}", en.name, en.source_file, lits.join(", "));
            }
        }

        Commands::AgyStatus => {
            let status = list_agy_models().await;
            println!("{}", serde_json::to_string_pretty(&status)?);
        }

        Commands::AgyPropose {
            model,
            extra_args,
            skill,
            query,
            standard,
            modality,
        } => {
            let conn = open_db(&cli.db)?;
            let skill_markdown = match skill {
                Some(path) => Some(std::fs::read_to_string(path)?),
                None => None,
            };
            let report = run_agy_and_stage(
                &conn,
                &AgyRunConfig {
                    model,
                    extra_args,
                    skill_markdown,
                    query,
                    standard_id: standard,
                    modality,
                    timeout_secs: 90,
                    proposed_by: "agent:agy".to_string(),
                },
            )
            .await?;
            println!(
                "Staged {} proposal(s) in pending_review ({} skipped): {:?}",
                report.staged_ids.len(),
                report.skipped.len(),
                report.staged_ids
            );
        }
    }

    Ok(())
}

fn write_or_print(
    output: Option<PathBuf>,
    content: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    match output {
        Some(path) => {
            std::fs::write(&path, content)?;
            println!("Wrote {} bytes to {}", content.len(), path.display());
        }
        None => {
            print!("{content}");
        }
    }
    Ok(())
}
