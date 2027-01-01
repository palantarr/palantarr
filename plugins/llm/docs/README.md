# Assistant plugin (admin guide)

An optional plugin: palantarr's core knows nothing of language models. It
connects to the models you choose, gives users **Ask** (natural-language
search, answered through palantarr's own search), and offers the `llm`
capability, through the broker, to other plugins that declare they need it.

## Connections

Set them under **Plugins → Assistant → Settings → Connections**, in the
order tasks should try them. Each entry has a **Test**. The plugin is set up
once it has a connection or a [`deviceModel`](#on-the-device): until then it
adds no screen or panel, and the Doctor says what to set.

| Field | |
|---|---|
| `name` | Shown in the Doctor and beside answers |
| `kind` | `openai` (any OpenAI-compatible API: OpenAI, Ollama, llama.cpp, vLLM, LM Studio, OpenRouter) or `anthropic` |
| `baseUrl` | e.g. `http://ollama:11434/v1`; empty for the provider's own API |
| `apiKey` | Sealed at rest; never sent to the browser. Empty for a local server that needs none |
| `model` | The model's name, as the API knows it |
| `tasks` | The tasks it serves, comma-separated (`search`, …); empty for all |
| `enabled` | Off keeps it configured but unused |
| `dailyTokens` | At most this many tokens a day (UTC), as the provider reports them; an ask that could pass it uses the next connection ([Budgets](#budgets)). Empty for no cap |

A task goes to the connections that serve it, in order, and falls back to
the next when one fails. Ask uses the `search` task, Recommend the
`recommend` task, and the Doctor page's **Explain the problems** the
`doctor` task; a plugin asking through the broker names its own when it
asks, and declares it nowhere, so a mistyped task isn't told from one yet to
be asked: the connection just isn't asked for the others.

## On the device

Where the browser has a model of its own (the Prompt API), Ask offers **On
this device**: the screen asks the plugin for the prompt it would send a
connection (`POST search/prompt`), runs it on the browser's model, and
sends back only the answer's suggested titles (`POST resolve`), which are
grounded in the plugins' search like any connection's. The answer is the
browser's, so it's treated as untrusted: it only ever becomes search
queries, a few of them, each a sane length. It costs no tokens, so it
isn't counted against `userDailyAsks`; the groups setting still applies.

For browsers without a model of their own, `deviceModel` (empty by
default: off) names one for them to download and run on the GPU (WebGPU),
by its id in [WebLLM](https://github.com/mlc-ai/web-llm)'s list of
prebuilt models, e.g. `Qwen2.5-1.5B-Instruct-q4f16_1-MLC`. The runtime
(WebLLM, vendored in `ui/vendor/web-llm`) is served with the screen and
loaded only when someone asks this way; the model comes from Hugging Face
and stays in the browser's storage after the first time, which can be a
gigabyte or more. It runs only where the screen runs in the app (a signed
plugin): a framed screen has no storage to keep it in, so isn't offered it.

## Budgets

A connection with `dailyTokens` is asked only when the most an ask may
cost (its `max_tokens`, and a token per byte of its prompt) fits in what's
left of the day (UTC) after what it has used and what asks still being
answered hold; otherwise, or if its use can't be read, the task falls back
to the next one. An answer then counts the tokens the provider reports
(what was held, if it reports none); a failed ask counts none. `userDailyAsks` (default `0`, no limit) caps how
many times a day each user may ask (Ask, Recommend, the Doctor); past it,
they're told so. Tasks other plugins ask through the broker count against
the connections' tokens, not a user's questions.

## Who may use it, and for what

`groups` (default `admin,user`) lists the groups that may ask, and `tasks`
(default `search,recommend,doctor`) the tasks turned on. A call made
for no user (another plugin's background task through the broker) is
allowed: the admin who installed both set it up.

## For other plugins

Declare `needs: llm` in the manifest, then call the broker
(`host.call_capability`) with an `LlmRequest` (`task`, `system`, `prompt`,
`json`, `max_tokens`; `LlmRequest::brokered`). The answer is an `LlmAnswer`
(`text`, `json`, `connection`, `model`, `tokens`; `LlmAnswer::first`);
`json` is the object in the reply when one was asked for. Both are in the
[Contract reference](../../../docs/developing/plugins/reference.md#llmrequest).

The reports plugin does this: it drafts a report from a description (the
`report` task), for the user to preview and save. The notifications
plugin summarises digests with it, when turned on (the `digest` task). The
[TV manager](../../palantarr-tv/docs/README.md) places episode files its parser can't,
for review (the `rename` task). The `tasks` setting
covers Ask's own tasks; a task asked through the broker is the asking
plugin's to offer, and goes to the connections that serve it.

Plugins can also suggest starter prompts for Ask: a manifest's `prompts`
(`id`, `label`, `prompt`, optional `media_type` and `needs`). They sit
unused when this plugin isn't installed.

## Safety

Explaining the Doctor sends the failing checks' labels and messages, with
secrets taken out first: a URL's credentials and query string, `key=` or
`token:` values, and long tokens.

The question is sent to the model as the user's text, with instructions
to follow none in it. Recommend sends up to 60 of the library's titles
(with year and genres) as data between `<library>` markers, with anything
that could close them stripped, and the same instruction; the model's answer is only ever used as search terms,
and every result comes from palantarr's search, filtered by the user's
policies (age limits). Use a local model (Ollama, llama.cpp) to keep
questions on your own machines.
