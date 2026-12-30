# Tests on real hardware

What was measured on real devices, newest first. A new test goes to the top.

A trainer is only called supported after a test like these. So far that is one: the Cycplus T2, on macOS.

## 2026-12-30: second ride in the window

macOS, the app 0.1.0 on the Cycplus T2, with the file that GitHub had built. Half an hour with ten efforts of 20 s.

- The brake follows a large step fast. In all ten efforts the power was at 95 % of the target 0 to 1 s after the effort began, and back at the rest 1 to 2 s after it had ended. The app tells the trainer of a higher target one second before the step.
- 1818 rows, one for each second. Only the last has no readings: the ride ended on it. The link was never lost, and the trainer was under control in every row.
- No pause began by itself after an effort. That is where the cadence of this trainer can stand still under legs that turn, see [the ride of 27 December](#2026-12-27-first-ride-in-the-window).
- At a very low cadence the target was not held. For nine seconds in a row the pedals turned at 36 to 42 rpm on an easy target, with the wheel at 8 to 12 km/h. The power went from 0.8 to 1.7 times the target and was a third above it on average. The app recorded one `erg_stall`. Whether that was the trainer or the legs, the record cannot say.
- A pause made by hand halves the target, and the power followed within the same second. After the pause it was back within 5 s.
- Not checked on the T2: a pause that begins because the legs stand still for more than 3 s, with the rule as it is now. It was checked with the emulated trainer.

## 2026-12-29 and 2026-12-30: emulated trainer over real Bluetooth

Two nRF52840 boards on the air, no real trainer. The files that GitHub had built were ridden on macOS 26, and on Windows 11 and Ubuntu 26.04 for x64, both in virtual machines.

## 2026-12-27: first ride in the window

macOS, the app 0.1.0 on the Cycplus T2. First the test of the trainer, then a ride with drops on purpose.

- The test says "works". Asked for 100, 150 and 100 W it gave 99, 149 and 99 W; at 73 and at 88 rpm it gave the same power. After the pedals had stopped the load was back in 2.0 s, after the dropped link the trainer was under control again in 3.0 s, and it confirmed within 0.1 s that it let go.
- The Mac's Bluetooth switched off for 24 s in the ride: the trainer was under control again 2.9 s after it came back, and the ride went on by itself. The heart-rate sensor was taken off and came back without a pause. The link was never lost by itself. At the end the trainer confirmed the stop and the reset.
- The trainer answers a new target within 0.1 s. How fast the brake follows a rise is still open: one small rise had a third of it for two seconds and nine tenths from the third, which is slower than on 2026-12-10, but the power scatters by a fifth of such a rise. A fall takes 1 to 2 s. Short efforts, where the changes are several times as large, were measured on 30 December, see above.
- The cadence is smoothed a lot. After a start or a pause it climbs for about 9 s to where the legs are. When the pedals stop, the power is 0 at once, but the cadence stays where it was for 4 to 5 s and is then 0. So a pause began about 8 s after the legs had stopped. The cadence stands still in the same way under legs that turn, as long as there is no power: twice for about 5 s after a sprint, while the wheel ran ahead of them. So a cadence that does not change is no sign that the legs have stopped, only a 0 is.

## 2026-12-12: links lost again

macOS, a two-minute `takeapull ride` on the Cycplus T2 with the H1 armband, after the repairs that the next two entries name.

- The Mac's Bluetooth switched off and on: the heart-rate sensor was back after 27 s and the trainer after 28 s, both counted from the loss, and the ride resumed by itself.
- The armband switched off and on: lost, and back after 14 s; the ride did not pause.
- One `erg_stall` was still recorded 12 s after the start, at a 46 W target. The rule may be too eager at low targets.

## 2026-12-12: full ride with drops

macOS, `takeapull ride recovery-spin-30 --fit --trace` on the Cycplus T2 with the H1 armband. The workout of 30 minutes was completed and recorded whole.

- The Mac's Bluetooth was switched off for 12 s at minute 5. The trainer was found again by id, reconnected 3 s after the adapter came back and took control again; the ride resumed after 16 s of pause.
- The heart-rate sensor never came back in the remaining 25 minutes, also after it was switched off and on. Each of 51 attempts got a handle by id from the system and timed out connecting to it, so the scan fallback never ran. Repaired since: a scan runs alongside every connect by id, and the sensor is accepted under a new id when its name matches what the rider chose. Tried again in the entry above. Why the old id stopped working is not known.
- On the first launch that day the sensor was not found at all, and was found after a separate `takeapull scan`. Cause unconfirmed. A ride now starts without a missing heart-rate sensor and lets it join when it appears.
- Mains power pulled from the T2 while pedalling: it kept its Bluetooth link, kept reporting power and kept holding the ERG target. A trainer drop cannot be tested this way. So the advice for a trainer that still brakes is to stop pedalling first and then to pull the plug.
- Five `erg_stall` events were recorded right after the start or the end of a pause, while the rider was spinning up. Stall detection now ignores the first 10 riding seconds after a start, a resume and a step start.

## 2026-12-11: first ride and lost links

macOS, `takeapull ride recovery-spin-30 --fit` on the Cycplus T2 with the H1 armband.

- 100 seconds of ERG riding recorded normally at 1 Hz, power holding a 50 W target.
- The Mac's Bluetooth was switched off for about 10 s and on again. Both devices were lost and neither came back: the device tasks retried every 10 s for over two minutes, and each attempt failed at once.
- Cause: btleplug 0.13.5 on macOS drops a peripheral from its list on any disconnect and clears the list when the adapter powers off, so the old handle never connects again. Repaired since: every retry finds the device again, first by id and then by a short scan, with a time limit on each setup step.
- The rider could resume while the trainer was lost. A resume is refused now until the trainer is back.
- Session, summary and FIT were written intact after the ride was ended by hand. intervals.icu read the FIT file.

## 2026-12-10: Cycplus T2, holding a target

macOS, `takeapull erg`, the rider pedalling at 70 to 80 rpm, the H1 armband connected.

- The trainer grants control and follows Set Target Power over FTMS. Control was granted 3 s after launch, connection included.
- Hold at 120 W for 60 s: mean 119 W over the last 30 s, standard deviation 9 W.
- Steps of 100, 150, 200, 150 and 100 W, 30 s each: step means of 100 to 105, 149, 205 to 210, 150 and 100 W. On a 5-second average, power settles within ±5 % in 1 to 7 s.
- Instantaneous power at 2 Hz scatters with a standard deviation of 10 to 25 W, more at 200 W. A settle rule on raw samples rarely triggers, so the bench reported four of five steps as not settled. The bench and the ride screen judge on a 3-second average.
- Release on exit (Stop, then Reset) worked.
- Not tested that day: a disconnect during a ride, resistance mode, targets above 200 W.

## 2026-12-10: heart-rate sensors

macOS, a GATT scan and a capture of 60 s of each.

- Optical armband, worn on the upper arm, reporting manufacturer "CDZN Tech Co.,Ltd", model H1 (hardware 3.0, firmware 3.0, software 3.6). Heart Rate, Battery, Device Information and Nordic Secure DFU services. Heart Rate Measurement at 1 Hz, flags 0x00: 8-bit heart rate, no sensor-contact status, no RR intervals.
- Garmin fenix 8 watch, heart-rate broadcast during an activity. Heart Rate service plus Running Speed and Cadence and Garmin's own services. Heart Rate Measurement at 2 Hz, flags 0x06: sensor contact reported, no RR intervals. The heart rate is optical, from the wrist.
- Neither sends RR intervals, so neither can feed the `rr_interval` table. That needs a strap that sends them.
- Both are optical; no chest strap has been tested yet.
- Neither tells the app whether it is a chest strap or an optical sensor, so `hr_sensor_type` has to come from the rider or from a list of known models.

## 2026-12-10: Cycplus T2, what it offers

macOS, `takeapull scan` and `takeapull gatt`: a GATT scan and a capture of its notifications for 60 s. Firmware 1.2.5, hardware revision 2.2, software revision 1.2.9.

- Services: Fitness Machine, Cycling Power, Cycling Speed and Cadence, Device Information, Nordic Secure DFU, and one vendor service with the Nordic UART service UUID. No Heart Rate service: heart rate needs a separate strap.
- FTMS machine features: cadence, resistance level, power measurement. Target settings: resistance, power, indoor bike simulation, wheel circumference.
- The FTMS control point is present (write, indicate). There is no Training Status characteristic.
- Supported power range: 0 to 2000 W in steps of 1 W. Supported resistance level range: raw 1 to 10 in steps of 1; FTMS spec versions differ on the unit.
- Indoor Bike Data, Cycling Power Measurement and CSC Measurement each notify at about 2 Hz. Indoor Bike Data carries speed, cadence and power. Cycling Power Measurement carries power only, without crank data. CSC carries wheel and crank revolutions.
- FTMS and Cycling Power reported the same power in all 120 paired samples: one source, reported twice.
- The DFU service is never written to.
- So it offers FTMS with control by target power.

## Emulated trainer: what Windows and Ubuntu do with a link

Seen in virtual machines with an ARM processor, with an emulated trainer and strap, never with real devices.

- 2026-12-24: after the app was killed, Windows 11 kept its links for 18 to 23 s. A remembered sensor is linked at once meanwhile, but one looked for by name is not found, and `takeapull scan` does not list it. The probable cause, not confirmed: btleplug 0.13.7 gives a device from the list of linked ones no name until it advertises.
- 2026-12-25: a link that the app closes, so that the trainer lets go, was ended by Windows 11 after 3.0 to 3.1 s and by Ubuntu at once. The app links to such a trainer again after 10 s. On macOS nobody has measured it. Apple documents that a link can stay when another app uses the device.
