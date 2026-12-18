# Troubleshooting and FAQ

> Answers to common questions about installing, recording, transcripts, minutes and updates.

## Is Cadenze free?

Yes. It's free and open source under the MIT license. The code is on [GitHub](https://github.com/infosecmonkey/Cadenze).

## Windows says it protected my PC

The Windows installer isn't code-signed yet. Click **More info**, then **Run anyway**. The Mac app is signed and notarized.

## Only my voice is in the recording (macOS)

Cadenze needs **Screen & System Audio Recording** permission to record the other side of a call. Open **System Settings → Privacy & Security → Screen & System Audio Recording**, turn on Cadenze, and restart it. Also check that system audio is on in **Settings → Transcription**. On Windows and Linux, recording uses the microphone only.

## The transcript didn't appear

Check **Settings → Transcription**: a Whisper model has to be downloaded once before the first transcript. Long meetings take a while to transcribe on slower computers.

## "From FluidVoice" doesn't find my recording

Turn on FluidVoice's **Local API** in its settings, and check that **Settings → Transcription** shows FluidVoice answering on the same port (47733 by default). Cadenze suggests recordings that overlap the meeting's start and stop times.

## Where do I add the people in a one-off meeting?

Click **People** in the meeting header, next to **Minutes**. See [Series and one-off meetings](series-and-one-offs.md#people).

## Someone didn't get the minutes

Open that meeting's **Minutes**. The send log shows who got which version and how. Resend to just that person.

## The update didn't install

Use **Settings → Updates → Check now** to try again. If it still fails, download the newest version from the [Releases page](https://github.com/infosecmonkey/Cadenze/releases/latest) and install it over the old one. Your data is kept.

## I lost data

Open **Settings → Backups** and restore the most recent backup. Your current data is backed up and set aside before a restore.

## Reporting a bug or asking for a feature

Open an issue on [GitHub](https://github.com/infosecmonkey/Cadenze/issues). Leave out customer names and meeting content.
