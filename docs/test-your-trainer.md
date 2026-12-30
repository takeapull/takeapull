# Test your trainer

Three minutes on the bike, and you know whether your trainer works with Take a Pull: the app finds it, changes the load, lets go, and finds it again when the link breaks. How exact your trainer is, the test does not say.

## Start it

Close every other app that uses the trainer, bike computers too: most trainers talk to one at a time.

[Open Take a Pull](open-the-app.md) and turn the pedals. When the trainer has woken up, press **Test my trainer**, to the right of the rider. Later the same test is behind **Test** in the settings, beside your trainer.

Choose a power that is easy for you: 100 W, unless you change it. What the app asks of your trainer is never above 150 W. Then press **Start**.

Rather without a window? [`takeapull check`](#in-a-terminal) does the same in a terminal.

## On the bike

The screen leads you through six short parts. The pedals get heavier and lighter by themselves: **keep one rhythm and one gear, and let the trainer do the rest.**

**Any key or a click stops it at once**, and the app takes the load away.

If the link breaks, nobody can take the load away until it is back, and the screen says: *Your trainer may still brake. If the pedals are heavy, stop pedalling and unplug it.* **Stop first, then pull the plug:** a trainer can live on your pedalling. Ours went on holding its target with the plug pulled while we pedalled.

## After

The app may ask what only you know, such as whether the pedals turn freely. Then you see the result: **works**, **works in part** or **does not work**, or that this ride could not tell.

**Report** shows everything that the test has written down. **Up to here nothing has been sent, and with *Send nothing* nothing ever is.** The key on its last page opens our form on GitHub in your browser with the report filled in, so GitHub has it from that moment. If the report is too long for an address, as most are on Windows, only make, model and result go along, and you paste the report. Everybody can read it once you submit the form, which takes a GitHub account.

A trainer that does not work gets its row in our table too, and that report is worth just as much.

### What is in the report

Make, model, firmware and hardware version, as the trainer tells them, or the model that you typed. What the trainer offers and how often it sends. What happened in each part: the watts, your rhythm, the trainer's speed, whether it let go and came back, how it answered each command. Your answers about pedals and gear. The version of the app, your system, the date.

No name, yours or the trainer's. No serial number: the app does not even ask for it. No Bluetooth address, no time of day, no place, no weight, no heart rate. A text of the trainer with a long number or an address in it is left out whole.

## In a terminal

`takeapull check` is the same test with the same words. It comes in the same download as the app.

**macOS.** Unpack [the download](open-the-app.md) with a double click, then in *Terminal* (Cmd-Space, type `terminal`, Enter):

```sh
cd ~/Downloads/takeapull-macos
xattr -d com.apple.quarantine takeapull
./takeapull check
```

The second line stops macOS from checking this one file, so type it only for a file that is [really ours](open-the-app.md#is-it-the-right-file). `No such xattr` is a fine answer. When macOS asks about Bluetooth, allow it.

**Windows.** Right-click the download, choose *Extract All*, open the folder `takeapull-windows`, click into [the address line](more-on-opening.md#takeapull-check-from-the-download) at the top, type `cmd`, press Enter. Then:

```bat
takeapull check
```

**Linux**, in the folder with the download:

```sh
tar xzf takeapull-linux.tar.gz
cd takeapull-linux
./takeapull check
```

It asks for the easy power: Enter for 100 W, or a number from 50 to 110. The report comes right after the result and is also written to `trainer-report.txt`, next to the command. Enter opens the form, `n` sends nothing.

[An example, and every rule](how-the-check-decides.md) · [What becomes public](privacy.md) · [When something goes wrong](how-the-check-decides.md#when-something-goes-wrong)
