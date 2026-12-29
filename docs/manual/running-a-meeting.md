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

**Chat** in the header (or **/**) opens a panel on the right. Type a word or two to search this meeting and earlier ones:

- tasks and their updates
- notes and decisions
- AI summaries
- transcripts

Results appear as you type, grouped by meeting, newest first, with the matching words highlighted. Words match their start, so *device* also finds *devices*. Task keys like *ACME-0042* and numbers like *340* work too.

- **Where to look:** this meeting, this series (the default), the whole customer, or all customers. A one-off meeting starts with the customer.
- **Filters:** Tasks, Notes, Decisions, Summaries, Transcripts. With none picked, everything is searched.
- **Opening a result:** click it, or press **↓** from the box and then **Enter**. A transcript result opens the Minutes page with the cursor on that line.
- If no passage has every word you typed, the panel says so and shows the passages with some of them.
- Transcripts are searchable once they're saved. A meeting that was recorded but not transcribed yet is listed under the results, so you can transcribe it.
- **Esc** closes the panel.

The search index stays on this Mac and is built from your data, including what arrives through sync. Nothing is sent anywhere.

## Record

**Record** in the header records the meeting while it runs. The first time in a series, Cadenze reminds you to tell everyone they're being recorded (some places require everyone's consent). See [Recording and transcripts](recording-and-transcripts.md).

## Stop

Press **Stop** when the meeting ends. The meeting is marked completed and recording stops. Then open **Minutes** in the header to write the summary and produce the PDF.

If you forget to stop a meeting (say, a laptop lid was closed), Cadenze notices the lack of activity, asks "Still in the meeting?", and stops it at the time activity stopped. **Settings → Meetings left running** sets how long it waits. Closing the app also stops a running meeting.
