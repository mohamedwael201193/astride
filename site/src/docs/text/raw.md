# Raw results

A number is worth as much as the file it is from. These are the files, and this is how to read one.

## How a file is built

1. **The head.** When it was, on which servers with which processors and kernel, how far they are from each other, and the build: the git tree of `worker/vmm` and the checksums of the programs that ran.
2. **The control.** What was wrong on purpose, and that it was found.
3. **The lines.** What happened, as it happened.
4. **In numbers.** One last line that says all in numbers. `./verify` counts it again from the lines above.

## All of them

[The results](/results) shows every file with all the numbers of its last line.

Every run of every build is in the [ledger](code:worker/try/halves/results/LEDGER.md). A number of an earlier build is true of that build and is no proof for this one. Nothing was thrown away, and the runs that failed are there too.

## How this site has them

A script reads the files and writes the data of the site, and no number of a measure is typed by hand. Where a file is missing, the sentence that needs it is missing too.
