# Usage demo for the README and the product page. Render with:
#
#   ACRUN_BIN=<dir containing the acrun binary and a no-op `open`> \
#   ACRUN_DEMO=<empty working directory> \
#   vhs docs/demo.tape
#
# It talks to the real AtCoder (ABC387 A). The no-op `open` keeps the browser
# from opening while recording; everything else is the real output.
Output docs/demo.mp4

Set Shell "bash"
Set FontSize 28
Set FontFamily "HackGen Console"
Set Width 1600
Set Height 1000
Set Padding 36
Set Theme "GitHub Dark"
Set TypingSpeed 40ms
Set WindowBar Colorful
Set WindowBarSize 40
Set Framerate 30

Hide
Type "export PS1='$ ' PATH=$ACRUN_BIN:$PATH ACRUN_CONFIG_DIR=$ACRUN_DEMO/cfg && cd $ACRUN_DEMO/work && rm -rf abc387 && clear"
Enter
Show

Sleep 500ms
Type "# 1. Fetch every sample of a contest"
Enter
Type "acrun new abc387 -o a,b"
Sleep 300ms
Enter
Sleep 3s
Type "cd abc387/a && ls tests"
Enter
Sleep 2s

Hide
Type `printf 'a, b = map(int, input().split())\nprint(int(str(a) + str(b)))\n' > main.py && clear`
Enter
Show
Type "# 2. Write your solution, then test it"
Enter
Type "cat main.py"
Enter
Sleep 1500ms
Type "acrun test"
Sleep 300ms
Enter
Sleep 4s

Hide
Type `printf 'a, b = map(int, input().split())\nprint((a + b) ** 2)\n' > main.py && clear`
Enter
Show
Type "# Fix it and test again"
Enter
Type "cat main.py"
Enter
Sleep 800ms
Type "acrun test"
Sleep 300ms
Enter
Sleep 3500ms

Type "# 3. Copy the code and open the submit page"
Enter
Type "acrun submit"
Sleep 300ms
Enter
Sleep 4s
