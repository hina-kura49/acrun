# acrun

[日本語](README.ja.md)

A small CLI for [AtCoder](https://atcoder.jp): fetch the samples, test your solution locally, and get ready to submit — with a Neovim integration.

```console
$ acrun new abc387
created abc387/a/main.py (4 samples)
created abc387/b/main.py (3 samples)
...
$ cd abc387/a && vim main.py
$ acrun test
sample-1     AC  21 ms
sample-2     AC  20 ms
sample-3     WA  22 ms
  input:
    45 11
  expected:
    3136
  actual:
    56
2/3 passed
$ acrun submit   # copies main.py and opens the submit page
```

## Why

[online-judge-tools](https://github.com/online-judge-tools/oj) and [atcoder-cli](https://github.com/Tatamo/atcoder-cli) have not been updated for years, and they break whenever AtCoder changes its pages (the login CAPTCHA, `MiB` memory limits, new language names, ...).

acrun keeps the part that touches AtCoder as small as possible:

- **Fetching samples** reads the task pages once.
- **Testing** runs entirely on your machine.
- **Submitting** does not post anything. It copies your code to the clipboard and opens the submit page, so you paste it and press the button yourself. Nothing breaks when AtCoder changes its submit form, and acrun never needs your password.

## Install

Homebrew (macOS / Linux):

```sh
brew install hina-kura49/tap/acrun
```

Shell script (macOS / Linux):

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/hina-kura49/acrun/releases/latest/download/acrun-installer.sh | sh
```

PowerShell (Windows):

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/hina-kura49/acrun/releases/latest/download/acrun-installer.ps1 | iex"
```

You can also download a binary from [Releases](https://github.com/hina-kura49/acrun/releases), or build it with Cargo:

```sh
cargo install --git https://github.com/hina-kura49/acrun
```

## Usage

| Command | What it does |
|---|---|
| `acrun new <contest>` | Create `<contest>/<task>/` with a solution file, `tests/` and `.acrun.toml`. Accepts an id (`abc387`) or any contest URL. `-o a,b` fetches only some tasks, `-l cpp` picks a language. |
| `acrun fetch <task URL>` | Fetch the samples of one task into the current directory (`-d DIR` to change it). |
| `acrun test [FILE]` (`t`) | Run the solution against `tests/*.in` and compare with `*.out`. Shows `AC` / `WA` / `RE` / `TLE`. `-e 1e-6` accepts numeric answers within an error. |
| `acrun submit [FILE]` (`s`) | Copy the solution to the clipboard and open the submit page. |
| `acrun login` / `logout` | Save / remove the `REVEL_SESSION` cookie (see below). |
| `acrun init` | Write the default config file and a templates directory. |

Comparison works like AtCoder's judge: tokens must match, while trailing spaces and the final newline are ignored. `TLE` is reported at twice the task's time limit, because local interpreters are often slower; an accepted sample that is slower than the limit is marked.

### Running contests

Tasks of a running contest are only visible to logged-in users. AtCoder's login page has a CAPTCHA, so acrun cannot log in with a password. Instead:

1. Log in to AtCoder in your browser.
2. Open the developer tools → Application (Storage) → Cookies → `https://atcoder.jp` and copy the value of `REVEL_SESSION`.
3. Run `acrun login` and paste it (it is not echoed).

The cookie is stored in `~/.config/acrun/session` with permission `600`. Treat it like a password. Past contests do not need it.

## Configuration

`acrun init` writes `~/.config/acrun/config.toml` (`$XDG_CONFIG_HOME/acrun` if set):

```toml
default_language = "python"
timeout_ms = 2000            # used when the task page has no time limit

[languages.python]
file = "main.py"
run = "python3 {file}"

[languages.cpp]
file = "main.cpp"
build = "g++ -std=c++20 -O2 -o {dir}/a.out {file}"
run = "{dir}/a.out"
```

`{file}` is the solution file and `{dir}` its directory. Built-in languages: `python`, `pypy`, `cpp`, `rust`. Add any language with a `file`, an optional `build` and a `run` command.

A template for new solution files goes to `~/.config/acrun/templates/<file>`, e.g. `templates/main.py`.

## Neovim

Requires Neovim 0.10 or later. With [lazy.nvim](https://github.com/folke/lazy.nvim):

```lua
{
  "hina-kura49/acrun",
  config = function()
    require("acrun").setup()
  end,
}
```

| Key / command | What it does |
|---|---|
| `<leader>at` / `:AcrunTest [args]` | Save and run the samples in a split. Press `q` to close it. |
| `<leader>as` / `:AcrunSubmit` | Save, copy the code and open the submit page. |
| `:AcrunNew <contest>` | Run `acrun new` in the current directory. |

Options (defaults shown):

```lua
require("acrun").setup({
  cmd = "acrun",
  keymaps = { test = "<leader>at", submit = "<leader>as" }, -- or false
  split = "botright 15split",
})
```

## Notes

- acrun reads AtCoder's HTML because there is no public API. If AtCoder changes its pages, fetching may stop working until acrun is updated — please open an issue.
- acrun waits between requests and only fetches when you run `new` or `fetch`. Please do not use it to put load on AtCoder.
- Check AtCoder's rules (especially on generative AI and automation) before using any tool in a rated contest.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.
