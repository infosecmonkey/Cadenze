# AI summaries

> Summarize a meeting's transcript and notes with Claude, OpenAI, Gemini, Azure OpenAI, or Ollama on your own hardware.

On the **Minutes** page, **Summarize with** writes a draft summary of the meeting from its transcript, tasks, notes and decisions. The summary is yours to edit before it goes in the minutes.

## Providers

| Provider | Where it runs | Set up in Settings → AI |
|---|---|---|
| Claude (Anthropic) | Cloud | API key |
| OpenAI | Cloud | API key |
| Google Gemini | Cloud | API key |
| Azure OpenAI | Your Azure tenant | Endpoint, deployment name and API key |
| Ollama on this computer | Local | Model name |
| Ollama on another machine | Your server (for example, a home server over Tailscale) | Name, address and model |

API keys are kept in the system keychain (the macOS Keychain on a Mac), never in Cadenze's database.

For Ollama on another machine, start it there with `OLLAMA_HOST=0.0.0.0` so it accepts connections from your computer.

## See what will be sent

**See what will be sent** shows the exact text going to the provider before anything is sent. Summaries are always optional: with no provider set up, write the summary yourself.
