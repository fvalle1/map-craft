[MapCraft field guide](Home.md) / Tracks and GPS

# Check the climb and send a GPX

## Where does it get steep?

Select one track with recorded heights. Move across the elevation profile to see the same point on the map. Turn on **Grade** to highlight slopes of 10% or more in either direction. A gap in the plot means heights are missing there.

![The Valley walk sample track with the same section highlighted on the map and elevation profile.](../../apps/mapcraft/tests/snapshots/map-profile.png)

Want to keep just the climb? Drag across the profile and choose **New track**. The original stays in your library. The copy leaves out sensor fields and incomplete timestamps.

## Take the trip with you

For a standalone file, select the items and choose **File → Export Selection…**. To copy them straight to a GPS or SD card, mount it as a drive in Finder.

1. Select the route or track and choose **File → Send to device…**.
2. Open the drive’s top folder, the one containing `Garmin/GPX/` or `GPX/`.
3. Compare the point counts in the preview. Adjust **Maximum points per track** to match your device. Choose **Send routes as tracks** if you want to send the planned line as a track.
4. Choose **Send GPX**. MapCraft writes a new dated file and keeps existing files. Wait for the transfer to finish, then eject the drive in Finder.

![Send to device showing a preview of the point count before and after simplification.](../../apps/mapcraft/tests/snapshots/map-device-send.png)

## Bring back your recording

Choose **File → Receive from device…**, open the drive, select the GPX file and choose **Import GPX**. Look in **From device** for the recording. MapCraft supports mounted GPX folders. MTP connections and FIT files are unsupported.

[Back to the field guide](Home.md)
