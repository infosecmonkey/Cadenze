# Minutes and sending

> Generate the PDF minutes, send them through Outlook or SMTP, and resend to anyone who missed them.

## Generate the minutes

After **Stop**, open **Minutes** in the meeting header.

1. Write an optional summary, or use an [AI summary](ai-summaries.md) and edit it.
2. Check the preview: attendance, decisions, tasks with their updates, and notes.
3. Press **Generate PDF**.

Every version is kept. Generating again makes a new version; the older ones stay listed.

## Send

**Send** offers three ways:

- **Open a draft in Outlook** (the default): opens a new message with the PDF attached and the recipients filled in, for you to check and send.
- **Send now (SMTP):** sends directly from Cadenze through your mail server. Set it up in **Settings → SMTP**. The password is kept in the system keychain.
- **Already sent another way:** records the send without sending, so the log stays complete.

The recipients come from **Gets minutes** in the meeting's [People](series-and-one-offs.md#people). The subject and message come from **Settings → Minutes email**, with placeholders such as `{customer}`, `{series}`, `{title}` and `{date}`.

## Action items

Under the minutes preview, **Action items** lists each owner's open tasks, as they'd receive them:

- the task key and title, its status and % complete
- the due date, with overdue tasks marked
- the latest update, and any open next steps
- "(supporting)" for a secondary owner, and "(via …)" for a task a team owns

Pick **From this meeting** (tasks created or updated in this meeting) or **All open** (everything not closed in the series). Closed tasks are left out.

- **Open PDF** makes a PDF of everyone's action items, one section per person, to show on screen or print. It's made fresh each time and isn't kept as a version.
- **Send** (or **Send action items** at the top) emails each person only their own list, as a draft in Outlook, through SMTP, or recorded as sent another way.

## Resending

Every send is logged for each recipient. When someone says they never got last week's minutes, open that meeting's Minutes and resend to just them.
