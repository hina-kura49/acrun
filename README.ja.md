# acrun

[English](README.md)

[AtCoder](https://atcoder.jp) 用の小さなコマンドです。例題を取ってきて、手元でテストし、提出の準備までします。Neovim からも使えます。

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
$ acrun submit   # main.py をコピーして提出ページを開く
```

## なぜ作ったか

[online-judge-tools](https://github.com/online-judge-tools/oj) と [atcoder-cli](https://github.com/Tatamo/atcoder-cli) は何年も更新されておらず、AtCoder の画面が変わるたびに壊れます（ログインの画像認証、メモリ制限の `MiB` 表記、新しい言語名など）。

acrun は、AtCoder に触れる部分をできるだけ小さくしています。

- **例題の取得**: 問題のページを1回読むだけ。
- **テスト**: すべて手元で動く。
- **提出**: 何も送信しない。コードをクリップボードにコピーして提出ページを開くので、貼り付けてボタンを押すのは自分。AtCoder の提出画面が変わっても壊れず、パスワードも要らない。

## 入れ方

Homebrew（macOS・Linux）:

```sh
brew install hina-kura49/tap/acrun
```

シェルのスクリプト（macOS・Linux）:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/hina-kura49/acrun/releases/latest/download/acrun-installer.sh | sh
```

PowerShell（Windows）:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/hina-kura49/acrun/releases/latest/download/acrun-installer.ps1 | iex"
```

[Releases](https://github.com/hina-kura49/acrun/releases) から実行ファイルをダウンロードしても、Cargo で作ってもかまいません。

```sh
cargo install --git https://github.com/hina-kura49/acrun
```

## 使い方

| コマンド | すること |
|---|---|
| `acrun new <コンテスト>` | `<コンテスト>/<問題>/` に解答のファイル・`tests/`・`.acrun.toml` を作る。番号（`abc387`）でも、コンテストの URL でもよい。`-o a,b` で一部の問題だけ、`-l cpp` で言語を選ぶ。 |
| `acrun fetch <問題の URL>` | 1問の例題を今のフォルダに取ってくる（`-d DIR` で場所を変える）。 |
| `acrun test [FILE]`（`t`） | `tests/*.in` を入力にして動かし、`*.out` と比べる。`AC`・`WA`・`RE`・`TLE` を表示。`-e 1e-6` で小数の誤差を認める。 |
| `acrun submit [FILE]`（`s`） | 解答をクリップボードにコピーし、提出ページを開く。 |
| `acrun login` / `logout` | `REVEL_SESSION` のクッキーを保存する／消す（下を参照）。 |
| `acrun init` | 設定ファイルの見本とテンプレートのフォルダを作る。 |

比べ方は AtCoder の採点と同じで、空白で区切った単位（トークン）ごとに比べます。行末の空白や最後の改行の有無は気にしません。手元のインタプリタは遅いことが多いので、`TLE` は問題の制限時間の2倍で判定し、制限時間を超えて正解したものには印を付けます。

### 開催中のコンテスト

開催中のコンテストの問題は、ログインしないと見られません。AtCoder のログイン画面には画像認証があるので、acrun はパスワードでログインできません。代わりに次のようにします。

1. ブラウザで AtCoder にログインする。
2. 開発者ツール →「Application」（Firefox は「ストレージ」）→「Cookies」→ `https://atcoder.jp` を開き、`REVEL_SESSION` の値をコピーする。
3. `acrun login` を実行して貼り付ける（画面には出ません）。

値は `~/.config/acrun/session` に、本人だけが読める権限（`600`）で保存します。パスワードと同じように扱ってください。終わったコンテストでは要りません。

## 設定

`acrun init` で `~/.config/acrun/config.toml`（`$XDG_CONFIG_HOME` があれば `$XDG_CONFIG_HOME/acrun`）ができます。

```toml
default_language = "python"
timeout_ms = 2000            # 問題のページに制限時間がないときに使う

[languages.python]
file = "main.py"
run = "python3 {file}"

[languages.cpp]
file = "main.cpp"
build = "g++ -std=c++20 -O2 -o {dir}/a.out {file}"
run = "{dir}/a.out"
```

`{file}` は解答のファイル、`{dir}` はそのフォルダに置き換わります。最初から入っている言語は `python`・`pypy`・`cpp`・`rust` です。`file`・`build`（なくてもよい）・`run` を書けば、どの言語でも足せます。

新しい解答のファイルの最初の中身（テンプレート）は、`~/.config/acrun/templates/<ファイル名>`（例: `templates/main.py`）に置きます。

## Neovim

Neovim 0.10 以降が必要です。[lazy.nvim](https://github.com/folke/lazy.nvim) なら次のように書きます。

```lua
{
  "hina-kura49/acrun",
  config = function()
    require("acrun").setup()
  end,
}
```

| キー／コマンド | すること |
|---|---|
| `<leader>at` / `:AcrunTest [引数]` | 保存して、下に開いた窓で例題を走らせる。`q` で閉じる。 |
| `<leader>as` / `:AcrunSubmit` | 保存して、コードをコピーし、提出ページを開く。 |
| `:AcrunNew <コンテスト>` | 今のフォルダで `acrun new` を実行する。 |

設定（書いてあるのは既定の値）:

```lua
require("acrun").setup({
  cmd = "acrun",
  keymaps = { test = "<leader>at", submit = "<leader>as" }, -- false で無し
  split = "botright 15split",
})
```

## 注意

- AtCoder には公開の API がないので、acrun は AtCoder の HTML を読んでいます。AtCoder の画面が変わると、acrun を直すまで取得できなくなることがあります。そのときは issue で知らせてください。
- acrun は取得のあいだに間をあけ、`new` と `fetch` を実行したときだけ取りに行きます。AtCoder に負担をかける使い方はしないでください。
- レーティングの付くコンテストで道具を使う前に、AtCoder のルール（とくに生成 AI と自動化について）を確かめてください。

## ライセンス

[Apache License, Version 2.0](LICENSE-APACHE) と [MIT license](LICENSE-MIT) のどちらかを選んで使えます。
