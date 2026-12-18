# Recording and transcripts

> Record a meeting, transcribe it on your computer, put names on each voice, or import a transcript from FluidVoice.

## Recording

Press **Record** in a running meeting. Audio stays on your computer as compact Opus files. **Record** again stops recording; the meeting keeps running.

- **macOS:** the call itself (the remote voices in Teams, Zoom or any other call app) is recorded as a second track alongside your microphone, so the transcript can tell you apart from "Remote". macOS asks once for **Screen & System Audio Recording** permission; you can turn this off in **Settings → Transcription**. Headphones give the cleanest separation.
- **Windows and Linux:** recording uses the microphone.

## Transcripts

When the meeting stops, the recording is transcribed on your computer with Whisper. Download a model once in **Settings → Transcription** (`small.en` is the default; larger models are slower and more accurate). No audio leaves your computer.

The transcript is on the meeting's **Transcript** card, ready for the [AI summary](ai-summaries.md).

## Names for each speaker (MacWhisper)

To label each speaker, choose **MacWhisper** under **Settings → Transcription → Engine** (macOS, requires MacWhisper). Cadenze still records; MacWhisper makes the transcript with the model selected in its app. Then use **Who's who** on the Transcript card to put real names on each voice before summarizing.

## FluidVoice

If you record calls with FluidVoice's meeting recorder (FluidMeet), Cadenze can import those transcripts with speaker names and times:

1. In FluidVoice's settings, turn on its **Local API**.
2. Record the call with FluidMeet.
3. On the meeting's Transcript card, press **From FluidVoice**. Cadenze suggests the recording that overlaps the meeting.

Your own voice is labelled with your first name, and anyone FluidVoice couldn't name appears in **Who's who**. **Settings → Transcription** shows whether FluidVoice is answering and holds its port (47733 by default).

## Before you record

Recording laws differ by place, and some require everyone's consent. Cadenze reminds you the first time you record in each series. Tell everyone, and keep recordings only as long as you need them.
