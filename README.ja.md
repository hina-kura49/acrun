<div align="center">

<img src="site/assets/icon.svg" width="96" height="96" alt="acrun のアイコン">

# acrun

**提出ボタンを押す前に、AtCoder の解答を手元で確かめる。**

**[製品ページ](https://hina-kura49.github.io/acrun/)** · [ダウンロード](#入れ方) · [使い方](#使い方) · [English](README.md) · 日本語

</div>

[AtCoder](https://atcoder.jp) 用の小さなコマンドです。コンテストの例題をまとめて取ってきて、1つのコマンドで全部の例題を手元で試し、どの例題がなぜ落ちたかを見せます。全部 AC になったら、コードをコピーして提出ページを開きます。Neovim からも使えます。

<p align="center">
  <img src="docs/demo.gif" alt="acrun new abc387 で例題を取得し、acrun test で 2 つ AC・2 つ WA と入力・期待する出力・実際の出力を表示、直すと 4 つとも AC、acrun submit でコードをコピーして提出ページを開く" width="900">
</p>

1. **`acrun new abc387`** — 問題ごとのフォルダに、解答のファイルと全部の例題を用意する。
2. **`acrun test`** — 全部の例題を走らせて `AC`・`WA`・`RE`・`TLE` を表示。落ちた例題は入力・期待する出力・自分の出力を見せる。
3. **`acrun submit`** — コードをクリップボードにコピーして提出ページを開く。貼り付けて提出するのは自分。

1.1 の新機能: **[`acrun problems`](#次に解く問題を選ぶ)** — 端末の中で AtCoder の全部の問題を難易度つきで眺め、解いた問題を隠し、Enter で次の問題を用意する。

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

ファイルを直接ダウンロードすることもできます。次のリンクは、いつも最新版を指します。

| OS | ファイル |
|---|---|
| macOS（Apple シリコン） | [`acrun-aarch64-apple-darwin.tar.xz`](https://github.com/hina-kura49/acrun/releases/latest/download/acrun-aarch64-apple-darwin.tar.xz) |
| macOS（Intel） | [`acrun-x86_64-apple-darwin.tar.xz`](https://github.com/hina-kura49/acrun/releases/latest/download/acrun-x86_64-apple-darwin.tar.xz) |
| Linux（x86_64） | [`acrun-x86_64-unknown-linux-gnu.tar.xz`](https://github.com/hina-kura49/acrun/releases/latest/download/acrun-x86_64-unknown-linux-gnu.tar.xz) |
| Linux（arm64） | [`acrun-aarch64-unknown-linux-gnu.tar.xz`](https://github.com/hina-kura49/acrun/releases/latest/download/acrun-aarch64-unknown-linux-gnu.tar.xz) |
| Windows（x86_64） | [`acrun-x86_64-pc-windows-msvc.zip`](https://github.com/hina-kura49/acrun/releases/latest/download/acrun-x86_64-pc-windows-msvc.zip) |
| チェックサム | [`SHA256SUMS`](https://github.com/hina-kura49/acrun/releases/latest/download/SHA256SUMS) |

macOS の実行ファイルは Apple の署名がないので、手でダウンロードすると「開発元を検証できません」と出ることがあります。そのときは一度だけダウンロードの印を外します（Homebrew とスクリプトでは不要）。

```sh
tar -xf acrun-aarch64-apple-darwin.tar.xz
xattr -d com.apple.quarantine acrun-aarch64-apple-darwin/acrun
sudo mv acrun-aarch64-apple-darwin/acrun /usr/local/bin/
```

## 使い方

| コマンド | すること |
|---|---|
| `acrun new <コンテスト>` | `<コンテスト>/<問題>/` に解答のファイル・`tests/`・問題文の `problem.md`・`.acrun.toml` を作る。番号（`abc387`）でも、コンテストの URL でもよい。`-o a,b` で一部の問題だけ、`-l cpp` で言語を選ぶ。 |
| `acrun fetch <問題の URL>` | 1問の例題と問題文を今のフォルダに取ってくる（`-d DIR` で場所を変える）。 |
| `acrun test [FILE]`（`t`） | `tests/*.in` を入力にして動かし、`*.out` と比べる。`AC`・`WA`・`RE`・`TLE` を表示。`-e 1e-6` で小数の誤差を認め、`-t 3000` で制限時間をミリ秒で決める。例題は同時に試す（CPU の数まで）。時間を正確に測りたいときは `-j 1` で1件ずつ。 |
| `acrun submit [FILE]`（`s`） | 解答をクリップボードにコピーし、提出ページを開く。 |
| `acrun login` / `logout` | `REVEL_SESSION` のクッキーを保存する／消す（下を参照）。 |
| `acrun init` | 設定ファイルの見本とテンプレートのフォルダを作る。 |
| `acrun shell-init <zsh\|bash\|fish>` | `acrun problems` のあとで問題のフォルダに移るための、シェルの関数を出す（下を参照）。 |
| `acrun problems`（`p`） | 難易度で問題を探して、1問を用意する（[下を参照](#次に解く問題を選ぶ)）。 |

比べ方は AtCoder の採点と同じで、空白で区切った単位（トークン）ごとに比べます。行末の空白や最後の改行の有無は気にしません。手元のインタプリタは遅いことが多いので、`TLE` は問題の制限時間の2倍で判定し、制限時間を超えて正解したものには印を付けます。

`tests/` に `my-1.in` と `my-1.out` を置けば、自分で作ったケースも一緒に試せます。

## 次に解く問題を選ぶ

`acrun problems` を実行すると、AtCoder の全部の問題が画面いっぱいの一覧で出ます。難易度は [AtCoder Problems](https://kenkoooo.com/atcoder/) と同じ色分けで、解いた問題には ✓ が付きます。
絞り込んで、ランダムに1問選ばせて、Enter を押せば、`acrun new` と同じフォルダができて、すぐ `acrun test` できます。

<p align="center">
  <img src="docs/problems.gif" alt="acrun problems で難易度の色つきの問題一覧が出る。検索し、ABC・緑・未解決に絞り、ランダムに1問選び、Enter で abc301/d に main.py と3つの例題ができる" width="900">
</p>

解いた問題に印を付けるため、最初に一度だけ自分の AtCoder の ID を教えます。`~/.config/acrun/config.toml` に次の1行を足します（その場だけなら `--user <ID>`）。

```toml
atcoder_user = "自分のID"
```

| キー | すること |
|---|---|
| `↑` `↓` / `j` `k` | 上下に動く（`PgUp` `PgDn`、先頭と末尾は `g` `G`） |
| `/` | 題名か ID で検索（`abc300 c` のようにも書ける） |
| `t` | コンテストの種類: 全部 → ABC → ARC → AGC → その他 |
| `d` / `D` | 難易度の色: 指定なし → 灰 → 茶 → … → 赤（`D` で戻る） |
| `u` | まだ解いていない問題だけ |
| `s` | 並べ方: 新しい順 → 古い順 → 易しい順 → 難しい順。次に開いたときは、前回の並べ方で始まります。 |
| `r` | 今の一覧からランダムに1問選ぶ |
| `Enter` | `acrun new` と同じように用意して（`abc300/c/` と例題）終わる |
| `o` | 問題のページをブラウザで開く |
| `?` / `q` | ヘルプ／終わる |

✓ は AC、✗ は提出したがまだ AC していない問題です。難易度に `?` が付いているものは、解いた人が少ないための推定値です。

**選んだ問題のフォルダに移る。** プログラムは、呼び出したシェルの今いるフォルダを変えられません。そこで acrun には、`Enter` のあとでシェルが自分で移るための小さな関数が付いています。

```sh
# ~/.zshrc か ~/.bashrc
eval "$(acrun shell-init zsh)"   # bash なら bash
# ~/.config/fish/config.fish
acrun shell-init fish | source
```

これを入れると、`acrun problems` → `Enter` のあと、そのまま `abc300/c/` にいるので、すぐ `nvim main.py` できます。

スクリプトからは、画面を開かずに同じ絞り込みが使えます。

```sh
acrun problems --list --type abc --diff 800-1199 --unsolved   # 表で出す
acrun problems --list --type arc --sort easiest -n 20 --json  # JSON で出す
acrun problems --random --diff 1200-1599 --unsolved           # 1問だけ選んで URL も出す
```

`--diff` は `下限-上限`・`下限-`・`-上限`、`--type` は `abc`・`arc`・`agc`・`other`、`--sort` は `newest`・`oldest`・`easiest`・`hardest`（付けないときは、前回画面で使った並べ方）、`-s 言葉` で検索です。問題名が韓国語の問題（AtCoder で開かれた韓国の大学のコンテスト）は、`--korean` を付けたときだけ出ます。

**AtCoder Problems に負担をかけない作り。** 問題の一覧・難易度・自分の提出は、有志の無料サービス [AtCoder Problems の API](https://github.com/kenkoooo/AtCoderProblems/blob/master/doc/api.md) から取ります。acrun は取ったものを手元に保存し（`~/.cache/acrun`、macOS は `~/Library/Caches/acrun`、Windows は `%LOCALAPPDATA%\acrun`）、取り直すのは1日に1回まで（`--refresh` で今すぐ取り直す）、取得のあいだは1秒以上あけ、提出は前回より後のものだけを取ります。ネットにつながらないときは、保存してある一覧をその旨を添えて出します。

問題文をまとめて取ることはしません。AtCoder から取るのは Enter を押した1問のページだけで、`acrun new` と同じです。

## こんなときに使う

- **ABC が始まった瞬間。** `acrun new abc432` を打てば、`a/`〜`g/` にテンプレートから作った解答のファイルと全部の例題がそろいます。ファイル作りではなく、A 問題を読むところから始められます。
- **例題 1 は通ったのに、例題 3 でペナルティを食らいそうなとき。** `acrun test` が全部の例題を試し、落ちたものの入力・期待する出力・自分の出力を見せるので、AtCoder より先に間違いに気づけます。
- **電車の中で過去問を解くとき。** 終わったコンテストはログイン不要です。`acrun fetch <問題の URL>` を一度実行すれば、あとは何度でも手元で試せます（オフラインでも動きます）。
- **「今日は何を解こう」と迷うとき。** `acrun problems` で、`t` で ABC、`d` で緑まで、`u` で未解決、`r` でランダム、Enter。迷い終わる前にフォルダができています。
- **Neovim から離れたくないとき。** `<leader>at` で保存して結果を下の窓に、`<leader>as` でコードをコピーして提出ページを開きます。

## 開催中のコンテスト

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
atcoder_user = "自分のID"    # なくてもよい。acrun problems の ✓ に使う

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
| `<leader>ap` / `:AcrunProblem` | 問題文（`problem.md`）を右に出す／隠す。タブで解答のファイルを初めて開いたときは自動で開き、`q` で閉じる。 |
| `:AcrunNew <コンテスト>` | 今のフォルダで `acrun new` を実行する。 |

設定（書いてあるのは既定の値）:

```lua
require("acrun").setup({
  cmd = "acrun",
  keymaps = { test = "<leader>at", submit = "<leader>as", problem = "<leader>ap" }, -- false で無し
  split = "botright 15split",
  problem = { auto_open = true, width = 0.45 }, -- width は画面に対する割合か、桁数
})
```

## 注意

- AtCoder には公開の API がないので、acrun は AtCoder の HTML を読んでいます。入力例・出力例の見出しが変わっても、別の手がかりでサンプルを探し、確かめるよう警告を出します。それでも見つからないときは「AtCoder の画面が変わったかもしれない」と表示し、記入済みの issue を開くリンクを出します。毎日 AtCoder を確かめる仕組みもあり、画面が変わると [`atcoder-change` の issue](https://github.com/hina-kura49/acrun/issues?q=label%3Aatcoder-change) が自動で立ちます。直った版は `brew upgrade acrun`（またはインストーラの再実行）で入ります。
- acrun は取得のあいだに間をあけ、`new` と `fetch`（と `acrun problems` で Enter を押したとき）だけ AtCoder に取りに行きます。`acrun problems` の一覧は AtCoder ではなく AtCoder Problems から取り、1日は保存したものを使います。AtCoder に負担をかける使い方はしないでください。
- レーティングの付くコンテストで道具を使う前に、AtCoder のルール（とくに生成 AI と自動化について）を確かめてください。

## ソースから作る

新しめの安定版の Rust があれば、次のように入れられます。

```sh
cargo install --locked --git https://github.com/hina-kura49/acrun
```

コードの構成・テスト・リリースの手順は [DEVELOPMENT.md](DEVELOPMENT.md)（英語）にあります。

## ライセンス

作者は kura です。[Apache License, Version 2.0](LICENSE-APACHE) と [MIT license](LICENSE-MIT) のどちらかを選んで使えます。

`acrun problems` の問題の一覧と難易度は、kenkoooo さんの [AtCoder Problems](https://github.com/kenkoooo/AtCoderProblems)（MIT）から取っています。acrun は AtCoder Problems とは関係のない個人の道具です。
