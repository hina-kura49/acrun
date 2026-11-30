# `acrun problems` demo for the README and the product page. Render with:
#
#   python3 docs/problems-demo.py /tmp/acrun-pdemo
#   ACRUN_BIN=<dir containing the acrun binary> ACRUN_DEMO=/tmp/acrun-pdemo vhs docs/problems.tape
#
# The problem list is real (AtCoder Problems, cached by the script); the user `you` and
# their AC marks are made up. Enter fetches one real task page from AtCoder.
Output docs/problems.mp4

Set Shell "bash"
Set FontSize 22
Set FontFamily "HackGen Console"
Set Width 1600
Set Height 1000
Set Padding 30
Set Theme "GitHub Dark"
Set TypingSpeed 60ms
Set WindowBar Colorful
Set WindowBarSize 40
Set Framerate 30

Hide
Type "export PS1='$ ' PATH=$ACRUN_BIN:$PATH ACRUN_CONFIG_DIR=$ACRUN_DEMO/cfg ACRUN_CACHE_DIR=$ACRUN_DEMO/cache && cd $ACRUN_DEMO/work && rm -rf abc* arc* && clear"
Enter
Show

Sleep 400ms
Type "# What should I solve next?"
Enter
Type "acrun problems"
Sleep 300ms
Enter
Sleep 1800ms
Down 3
Sleep 700ms

# Search by title or id
Type "/"
Sleep 300ms
Type "grid"
Sleep 1300ms
Escape
Sleep 600ms

# ABC only, green difficulty, not solved yet
Type "t"
Sleep 1000ms
Type "d"
Sleep 350ms
Type "d"
Sleep 350ms
Type "d"
Sleep 1100ms
Type "u"
Sleep 1500ms

# Let acrun choose
Type "r"
Sleep 1400ms
Type "r"
Sleep 1800ms

# Set it up like `acrun new`
Enter
Sleep 3s
Type "cd abc*/*/ && ls tests"
Sleep 300ms
Enter
Sleep 2500ms
