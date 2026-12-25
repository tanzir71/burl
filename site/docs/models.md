# Local models and OpenRouter

[Burl for Windows](../install/) includes the model client. Download model weights separately through your local server. You can keep using the terminal and skills when every server is stopped.

## Choose a model

Open Models with Ctrl Shift M or `/model`. Burl checks Ollama, LM Studio and llama.cpp on this computer. Choose Look again after you start a server or load a model. Press 1, 2 or 3 to cycle through that server’s available models. You can also enter `/model` followed by a model name. The choice lasts for this session.

- **Ollama** uses the loopback address in `OLLAMA_HOST` or `127.0.0.1:11434`. With Ollama running, Download installs `qwen3.5:4b` through Ollama. Allow about 4 GB. Burl selects that model automatically when present. It requests an 8,192-token window and 15 minutes of idle time.
- **LM Studio** uses `localhost:1234`. Set the context length to at least 8,192 when loading the model.
- **llama.cpp** uses `127.0.0.1:9931` or port 8080. Start the server with `-c 8192` for the full window.
- **Another address** accepts a local server with OpenAI-compatible models and chat endpoints. For example, use `/model 127.0.0.1:8081`. Choose only a server you trust to keep prompts local.

Discovery uses local GET requests. Typing a request can warm the chosen model. A download contacts the model registry only when you choose it.

## Inspect the request

Type `/context` followed by your request to preview the prompt. The bar estimates the space used by each part. Read it exactly shows the system and user text after masking. Last send shows the latest available model call. A server that reports cache reuse supplies the previous call’s count.

Shorten removes old outputs from the conversation. Clear conversation removes previous requests and their commands from that context. Neither deletes terminal history. The latest terminal block can still appear in Right now. Inspect it with Full output.

## Review a proposed command

A matched skill still uses its own steps and checks. For unmatched requests, the model can pick a skill and fill blanks or propose up to three commands. Burl asks for missing values and shows a preview before running a proposal. Tab edits the commands. Enter checks the edited lines again. Esc stops the request.

Burl checks literal commands, installed programs, available flag information and file paths it can identify. Some programs do not publish usable help. Review the arguments and targets yourself, especially changes to files and network destinations. A successful exit alone cannot show whether a command did what you intended.

To ask what a command means, use `/explain git status -sb`. With no argument, `/explain` uses the last command. Explanations never execute commands.

A checked plan can be recalled in the same folder and shell with unchanged tools. Burl checks the plan again and gets live output when you run it. [How local history works](../../privacy/).

## Fix one failing test

In a source build after Windows 0.2.0, you can also type “fix the failing test” to start a test repair directly. If two patches produce the same failure, Burl restores the file and stops trying that model. Switching to a configured remote model still requires your approval.

Run `/fix` in the root of a Git repository. A known error in the last block takes priority. Otherwise Burl saves a Git ref, asks before running project code and finds the first failing test. Use this only in a project you trust. Test runners execute code from the project and can have side effects of their own.

Supported runners include Cargo, Node’s built-in test runner, unittest and pytest. For example, put “Tests run with cargo test” on its own line in `.burl/memory.md`. Burl recognizes specific commands. It cannot run arbitrary scripts from project notes.

Burl looks for a single named function in tracked source. It stops when the target is unclear. Review the proposed change with Enter, edit it with Tab or press R to ask again. A source file that also contains tests requires separate approval. After the focused test passes, the whole suite must pass with at least as many tests. Alt U restores the original file while the result is open. Newer edits block restoration.

## Optional OpenRouter

Open Models and choose Sign in or Use a code. In the second flow, copy the one-time authorization code from the browser and choose Paste code in Burl. Keep the key limit at $10 or lower and its expiry within 90 days. The key stays in the OS keychain. Use saved key reconnects after a restart. Disconnect removes the local credential. Revoke the key separately on OpenRouter.

Burl offers a remote repair after two local attempts or when there is no local model. Use `/explain --remote git status` to request a remote explanation. The estimate uses the model’s listed token prices and response limit. Actual cost depends on usage. Check the exact masked text before choosing Send once. Esc cancels.

- `/usage` shows local totals. Refresh checks the key balance and current prices.
- `/local` enables Stay on this machine. Turn it off in Models to allow remote steps again.
- Keep it free allows only zero-priced free variants and disables paid fallbacks. If none are available, the request stops.
- Enter `/model` followed by a model ID to choose a model from the connected catalogue for remote steps.

The OpenRouter flow has been tested against an isolated service. A live account and actual provider billing still need verification.
