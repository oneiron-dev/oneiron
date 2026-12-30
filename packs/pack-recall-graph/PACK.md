# recall_graph

Opt-in compiled reads for written recall plans. Each `recall_graph.arm.*`
verb accepts `recall.form.arm_asked` and returns `recall.form.arm_rows`.
It requires the verb power and Memory read sight. No answer, index or
reader state is retained by the pack.

* `exact_lemma_fuzzy`, `subword_ngram_bm25` and `dfr_rare_anchor` match
  inflections, stems, spelling variants and rare concepts. `span_proximity`
  prefers compact, ordered matches. `directive_rule` looks for standing
  instructions and preferences.
* `graph_ppr`, `graph_ppr_discover` and `graph_heat` diffuse relevance over
  rare terms, phrases, semantic neighbors and chronological links. Discovery
  omits the starting set. PPR restart `alpha` defaults to 0.24 (0.05–0.85);
  heat `tau` defaults to 1.35 (0.1–5). `temporal_phase_ppr` favors the
  direction asked for; `temporal_strata_ppr` spreads hits across epochs.
* `rm3_lexical_r2` expands query stems from feedback. `gar_corpus_graph`
  adds one hop of neighbor support. `exchange_session_ppr` links user and
  assistant turns within sessions, separated by gaps over 30 minutes.
  Transcript prefixes take precedence over writer class for ranking only.

All statistics come from this call's visible records, claims and entities
(including document text), filtered by kind, place and time. Seeds resolve
only within that corpus and are never returned. Without a visible seed,
the seed-consuming reads start from the three lexical rankings above.
Scans default to 2,048 rows (`max_corpus`: 1–4,096). Results default to 64
and are capped at 512. A cut scan, elapsed deadline or truncated result
sets `stopped_at_limit`.
