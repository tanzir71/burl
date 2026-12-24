# Local models in the source build

The Windows 0.1 installer runs the shell and built-in skills. To try local models, [build the current source](../install/). Burl ships without model weights. You can keep using the terminal and skills when every server is stopped.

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
