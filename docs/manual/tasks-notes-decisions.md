# Tasks, notes and decisions

> Tasks with keys, assignees, status and updates; notes; decisions; and merging duplicates.

## Tasks

A task is an action item that lives with the series until it's closed. Each one gets a key from the customer's short code, such as `ACME-0042`.

A task has:

- a title and description,
- **assignees**: one primary and any number of others, or a team,
- **severity** and **criticality** (Low, Medium, High, Critical),
- a **status**: Open, In progress, Pending, Delayed or Closed,
- **next steps** (see below),
- a due date and time. Picking a date fills in the default time, 9:00 AM unless you change it in **Settings → Tasks**. A task that isn't closed shows as **Delayed** once its due time passes. Tasks from before due times have a date only, and are due at the end of that day.
- **% complete**, which follows its latest update.

### Updates

Each time a task is discussed, add an update (**U** on the selected task): what changed, and optionally a new % complete. Updates form a timeline under the task, each stamped with the meeting it was given in, so the history reads meeting by meeting.

### Next steps

Under a task's description, **Next steps** holds short lines of what comes next. Type one in **Add a next step** and press **Enter**.

- **Tick** a step when it's done.
- **Edit** or **Remove** it.
- **Make it a task** turns it into a task of its own in the same series, with its own key, owners and due date. The step stays, crossed out, with a link to the new task.

A task card shows how many next steps are still to do. Open next steps also go out with [action items](minutes-and-sending.md#action-items), and they're found by Chat's search. When tasks are merged, their open next steps move to the task they were merged into.

## Notes

A note is free-form text for anything worth keeping that isn't a task: context, background, what someone said. Notes belong to the meeting they were taken in.

## Decisions

A decision records what was agreed, who decided it, and which tasks it affects. Decisions appear in the minutes in their own section.

## Merging

When the same task was raised twice, open the one to keep and use **Merge others into this…** (or **Merge into a task…** on a note, or Cmd+K). The kept task keeps its key. The others close as "Merged into …", and their history is on the kept task's **History** tab, where **Send to main card** copies any entry into its updates.
