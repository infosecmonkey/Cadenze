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

## Resending

Every send is logged for each recipient. When someone says they never got last week's minutes, open that meeting's Minutes and resend to just them.
