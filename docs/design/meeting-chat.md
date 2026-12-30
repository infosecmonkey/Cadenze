# Design: search and ask, inside a meeting

Status: **phases 1 (search) and 2 (ask) built, 2026-12-29**, with the user manual searchable and shown in a Help panel. Phase 3 (embeddings) only if needed. Where phase 2 differs from this design, see DECISIONS.md, "Asking in Chat".

## 1. Goal

In a meeting, a **Chat** button at the top opens a panel. In it you can:

- **Search** the customer's tasks (and their updates), notes, decisions, AI summaries and transcripts, from this meeting and earlier ones. Example: "devices", or "change freeze".
- **Ask** a question in plain words and get a short answer with its sources. Example: "How many devices did they say they had?"

It must work fully offline: search always, and asking with a local model through Ollama. A cloud provider is optional, chosen per question, as with summaries today.

## 2. Principles

1. **Search is the foundation.** Asking is search plus a model that reads the results. If the model is slow, missing or wrong, the search results under the answer still show what was said.
2. **Every answer shows its sources:** meeting, date, and where (task key, note, or transcript time). Each source is a link to that place.
3. **Small context, so small models work.** The model never sees your whole history, only the dozen or so passages that search found. That is a few thousand words, which a small local model handles well.
4. **Nothing leaves the Mac** unless you pick a cloud provider for that question, the rule summaries already follow. **See what will be sent** shows the passages first.
5. **The index is derived data.** It's rebuilt from the database and never synced. Synced rows are indexed as they arrive, so every Mac can search everything.

## 3. What you see

- **Chat** in the meeting header, next to People. Keyboard: `/` opens it with the cursor in the box, and Esc closes it.
- A panel on the right side, so the meeting stays visible.
- **Scope** at the top: *This meeting*, *This series* (the default), *This customer*, or *All customers*.
- One box. Enter does both:
  - The search results appear at once.
  - If a model is set up, it answers above them a moment later, with numbered sources like [1] and [2] that match the results.
- **Results** are grouped by meeting, newest first. Each shows its kind (Task, Update, Note, Decision, Summary, Transcript), the matching words highlighted, and the meeting date.
  - Clicking a result opens that meeting. A transcript result scrolls the transcript to that spot.
- **Filters:** *Tasks*, *Notes*, *Decisions*, *Transcripts*.
- **Model** picker: *Search only*, *Ollama (this Mac)*, *Ollama (your remote one)*, or a cloud provider, using the AI settings you already have.
- Follow-up questions keep the conversation within the same scope. The panel's history isn't saved.

**What's searchable when:**
- **The meeting you're in:** whatever you've typed so far. Its transcript appears once you've transcribed or imported it after Stop.
- **Past meetings:** everything, including their transcripts.
- **No transcript yet:** the meeting is still searchable through its tasks, notes and decisions. A meeting with a recording but no transcript shows a hint in the results: "Recorded, not transcribed".

## 4. How search works

- **Index:** an SQLite FTS5 table, `search_index`. FTS5 is already compiled into the SQLite that Cadenze ships, so there's no new dependency. It's local and not synced, and stays out of `rows::TABLES`.
  - Columns: kind, row id, meeting, series, customer, a position (a transcript chunk's start time), and the text.
  - Tokenizer: `unicode61` with prefix matching, so "device" also finds "devices".
- **What goes in:**
  - task title and description
  - each task update
  - note body
  - decision title and body
  - the AI summary
  - transcripts, split into chunks of about 60 seconds or 150 words, cut at line breaks and keeping speaker and timestamp
- **Kept current by triggers** on those tables, which also fire when sync applies rows, and are not tied to sync. A migration builds the index for existing data.
  - Deleted rows leave the index.
  - A transcript is re-chunked whenever it changes.
- **Ranking:** BM25 (FTS5's own), with a small boost for newer meetings and for the scope's own meeting. Results per question: 30 shown, and up to 12 passed to a model.
- **Numbers and keys** are searchable as written, for example "340" or "ACME-0042".

## 5. How asking works

1. **Better search words (optional).** The model turns the question into search terms. "How many devices did they say they had?" becomes something like `devices OR firewalls OR fortigates OR units OR appliances`. Small models do this well, and it's what makes keyword search work for questions.
2. **Search** with those terms in the chosen scope. The top 12 passages, each with its meeting date and kind, go into the prompt.
3. **Answer.** The prompt tells the model:
   - answer only from the passages
   - cite them by number
   - quote the figure or words used
   - say "Not found in these meetings" when they don't answer it

   The answer streams into the panel.
4. **Check the citations.** Citations that don't match a passage are dropped, so an answer can't point at a source that wasn't there.

The prompt template lives in Settings next to the summary prompt, and can be edited.

## 6. Local models: is a small LLM enough?

**Yes, for this kind of question.** The hard part, finding the right passages, is done by search. The model only has to read about 3,000 words and pull out the answer. On an Apple Silicon Mac:

- **A 3–4B model**, such as current small Llama, Qwen, Gemma or Phi-class models: fast, a few seconds per answer. It's good at "what did they say about X", and weaker at combining facts across many meetings.
- **A 7–9B model:** noticeably better at follow-ups and at saying "not found" rather than guessing. It needs about 8 GB free, and takes a few more seconds.
- **A bigger model on another machine:** Cadenze's remote Ollama setting (over Tailscale) can point at a larger model on a machine with more memory, and every Mac can use it.

**Where small models struggle:**
- totals across many meetings ("how many tasks did we close this year?")
- questions whose answer isn't written down anywhere

Totals are better answered by the dashboard, or a later "structured questions" feature. The panel suggests the dashboard when a question looks like a count of tasks.

**Recommendation:** ship with Ollama as the default when it's running, a suggested model in Settings, and search-only as the fallback.

## 7. Later: meaning search

Keyword search plus the model's added search words covers most questions. If it misses too often, add **embeddings**, so that "how many devices" also matches "they run 340 FortiGates" without sharing a word.

- Ollama can make embeddings locally (`nomic-embed-text`-class models).
- They'd be stored next to the index and combined with BM25.
- This adds one more model download and a background indexing job, so it's deferred until search alone proves not to be enough.

## 8. Privacy and safety

- **Search and Ollama** keep everything on this Mac or your own hardware.
- **Cloud providers:** only the selected passages and the question are sent, only when picked for that question, and **See what will be sent** shows them first. API keys stay in the keychain, as now.
- **Read-only:** the model can't change data. It only answers.
- **Nothing is logged.** Questions and answers aren't stored, except in the open panel.

## 9. Plan

| Phase | What | Rough size |
|---|---|---|
| 1 | Search index (migration, triggers, transcript chunking, backfill), search API with scopes and filters, Chat panel with search only, `/` shortcut, jump to a transcript spot | 1 session |
| 2 | Ask: query expansion, prompt, citations check, streaming, model picker (Ollama local/remote, cloud with preview), prompt in Settings | 1–2 sessions |
| 3 | Optional: embeddings with Ollama, if search alone misses too much | 1 session |

**Tests:**
- Index: triggers keep it in step for each kind, including synced rows and deletions; chunks carry correct times.
- Search: scope, filters, ranking order, prefix matching, numbers and task keys.
- Ask: the prompt holds only the passages, unknown citations are dropped, "not found" is handled. A stub model is used in tests.
- Playwright: open with `/`, search, filter, open a result, keyboard only.

## 10. Open questions

1. Should search also cover the minutes PDFs? They duplicate the rows, so the suggestion is no.
2. Should *This series* or *This customer* be the default scope? Suggested: series, one click to widen.
3. Should the chat also be on the customer and series pages, not only in meetings? It's cheap once built. Suggested: yes, in phase 2.
