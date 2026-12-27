# Interactive shells (the Shell app's terminal, the serial console): the folder in the prompt,
# `~` for the home folder (BusyBox ash, FEATURE_EDITING_FANCY_PROMPT).
if [ -n "$PS1" ]; then
	PS1='\w \$ '
fi
