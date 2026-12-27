# Hands at the Mac, for the live tests: types into this pane what a test puts at
# ~/hands.<pane>. No phone can do that where the pane is kept on the Mac.
perl -e '
    $SIG{TTOU} = "IGNORE";
    my ($file, $shell) = (glob("~/hands.") . $ARGV[0], getppid);
    open(my $tty, "+<", "/dev/tty") or exit;
    while (kill 0, $shell) {
        if (-e $file && open(my $from, "<", $file)) {
            my $keys = do { local $/; <$from> };
            close $from;
            unlink $file;
            ioctl($tty, 0x80017472, my $key = $_) for split //, $keys;    # TIOCSTI
        }
        select undef, undef, undef, 0.05;
    }
' ${NYX_PANE#*:} </dev/null &>/dev/null &!
