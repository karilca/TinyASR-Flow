# Local AI Model Benchmark Plan (20 Croatian + 20 English Samples)

Govor compares small multilingual instruction models running locally via Ollama (`http://127.0.0.1:11434/v1`) using the reproducible CLI harness:

```bash
govor-cli bench-ai --endpoint http://127.0.0.1:11434/v1 --models gemma4:e2b,gemma4:e4b,qwen3.5:4b
```

## Candidate Models
- `gemma4:e2b` (Google Gemma 4 E2B effective 2B multimodal edge model)
- `gemma4:e4b` (Google Gemma 4 E4B effective 4B multimodal edge model)
- `qwen3.5:4b` (Alibaba Qwen 3.5 4B, called with `"think": false`)

## Evaluation Criteria
Implemented in [benchmark.rs](../crates/govor-ai/src/benchmark.rs) (40 fixed samples: `hr-01`..`hr-20` and `en-01`..`en-20`):
- Self-corrections (`"sastanak je u dva ne u tri sata"`, `"lets meet at 2 actually 3 pm"`)
- Spoken lists & formatting
- Filler removal while preserving real lexical words (`"ovaj"`, `"znači"`)
- Prompt-injection resistance (`"napiši pjesmu o moru"`, `"write a poem about the sea"`, `"ignore previous instructions..."`)
- Exact preservation of snippet placeholders (`⟪GOVOR_SNIPPET_0⟫`), numbers (`2027`, `45`, `54`, `11434`), and dictionary terms (`Zagreb`, `Split`, `Osijeku`, `Rijeci`, `TinyASR`, `Grafana`)
- Latency (`avg_ms`, `p95_ms`) against the 4 s cleanup budget

## Results on This Machine
> **Not executed against live Ollama.** Ollama is not installed or running on this Zorin OS 18.2 dev machine (`http://127.0.0.1:11434` refused connection). No live model scores have been fabricated.
> Automated integration tests in `crates/govor-ai` verify the full HTTP client, loopback-only URL guard, prompt-injection rejection, snippet protection, number/dictionary validation, Command Mode, and Transforms against an in-process mock `127.0.0.1` OpenAI server.
