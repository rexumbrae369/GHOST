# Recorded with vhs (https://github.com/charmbracelet/vhs): vhs docs/demo.tape
# Needs `ghost` on PATH. Runs about 18 seconds.
Output docs/assets/demo.gif

Set Shell "bash"
Set FontSize 18
Set Width 1000
Set Height 520
Set Padding 20
Set Theme "Catppuccin Mocha"
Set TypingSpeed 45ms

Hide
Type "export GHOST_HOME=/tmp/ghost-demo/.ghost PS1='$ ' && rm -rf /tmp/ghost-demo && clear"
Enter
Show

Type "ghost init"
Enter
Sleep 1.5s

Type 'ghost run "create hello.txt with hello" --provider mock --seed 7'
Enter
Sleep 2.5s

Type "ghost trace run_ff55"
Enter
Sleep 2.5s

Type "ghost audit verify"
Enter
Sleep 3s
