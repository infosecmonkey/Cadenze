# Running a meeting

> Start a meeting, take the roll call, capture tasks, notes and decisions in the feed, and stop it.

## Start

Open the meeting and press **Start**. The elapsed time runs in the header, and the roll call opens.

## Roll call

The roll call lists the meeting's people, grouped by side: Customer, your company, and Partner. Check each person as they join; Cadenze stamps the time. For each person you can also set how they joined (in person, web meeting or phone); it starts from the series' usual way. Add someone who wasn't expected with the quick **Add attendee** field. Press **R** to open the roll call again later.

## The feed

The feed is one list of everything in the meeting:

- open tasks carried over from earlier meetings,
- new tasks, notes and decisions from this meeting.

Each item has a type badge. The filter bar above it toggles tasks, notes and decisions, and filters by status and assignee. Filters are remembered for each series.

Use **J** and **K** to move the selection, **E** to expand an item, **Enter** to edit it in place, and **U** to add an update to the selected task.

## The entry bar

The entry bar at the bottom is the fastest way to capture things while people talk:

- **T**, then type: a new task
- **N**: a new note
- **D**: a new decision

**Enter** saves. **Shift+Enter** saves and opens the full editor. See [Tasks, notes and decisions](tasks-notes-decisions.md) for what each holds.

## Chat: search earlier meetings

**Chat** in the header (or **/**) opens a panel on the right. Type a word or two to search this meeting and earlier ones, or ask a question (see [Asking a question](#asking-a-question) below):

- tasks and their updates
- notes and decisions
- AI summaries
- transcripts

Results appear as you type, grouped by meeting, newest first, with the matching words highlighted. Words match their start, so *device* also finds *devices*. Task keys like *ACME-0042* and numbers like *340* work too.

- **Where to look:** this meeting, this series (the default), the whole customer, or all customers. A one-off meeting starts with the customer.
- **Filters:** Tasks, Notes, Decisions, Summaries, Transcripts, Manual. With none picked, everything is searched.
- **From the manual:** sections of this manual that match are listed under the results, so "how do I resend the minutes" finds its answer. Clicking one opens it in Help.
- **Opening a result:** click it, or press **↓** from the box and then **Enter**. A transcript result opens the Minutes page with the cursor on that line.
- If no passage has every word you typed, the panel says so and shows the passages with some of them.
- Transcripts are searchable once they're saved. A meeting that was recorded but not transcribed yet is listed under the results, so you can transcribe it.
- **Esc** closes the panel.

The search index stays on this Mac and is built from your data, including what arrives through sync. Searching sends nothing anywhere.

### Asking a question

Pick a model under **Answer with**, type a question such as *How many devices did they say they had?*, and press **Enter**. The answer appears above the search results, with numbered sources: click a number, or a source under the answer, to open it.

- **How it works:** Cadenze searches first, then the model reads only the dozen or so passages found (from your meetings and from this manual) and answers from them. It cites each fact; a citation of anything it wasn't given is removed. When the passages don't answer the question, it says *Not found in these meetings*, and the search results are still there to look through.
- **Better search words:** a local model first suggests other words for what you asked (for example *firewalls* for *devices*), so passages that say it differently are found too.
- **Follow-ups** keep the conversation and the scope. **New conversation** starts over. Nothing is saved: closing the panel forgets it.
- **Which model:**
  - **Search only:** no model; just the results.
  - **Ollama (this Mac)** is picked when it's set up, and nothing leaves your computer. A 3–4B model answers in a few seconds; a 7–9B model is better at follow-ups and at saying when something isn't there.
  - **Ollama on your remote machine** can run a bigger model, over your private network.
  - **A cloud provider** (Claude, OpenAI, Gemini, Azure OpenAI) gets your question and the passages found, only when you press Enter with it picked, and it's picked again each time you open Chat. **See what will be sent** shows exactly that text first. If Ollama runs on this Mac, it still picks the search words, so the question doesn't go out first on its own.
- Models are set up in [Settings → AI](settings.md); the prompt is there too, as **Chat question prompt**.
- Counting tasks ("how many tasks are open?") is best left to the series **Dashboard**, which is exact; the panel links to it.

## Record

**Record** in the header records the meeting while it runs. The first time in a series, Cadenze reminds you to tell everyone they're being recorded (some places require everyone's consent). See [Recording and transcripts](recording-and-transcripts.md).

## Stop

Press **Stop** when the meeting ends. The meeting is marked completed and recording stops. Then open **Minutes** in the header to write the summary and produce the PDF.

If you forget to stop a meeting (say, a laptop lid was closed), Cadenze notices the lack of activity, asks "Still in the meeting?", and stops it at the time activity stopped. **Settings → Meetings left running** sets how long it waits. Closing the app also stops a running meeting.
