-- The days asked for are now read from the newest message down, so window_uid is
-- the lowest UID reached. One that was cut off while reading upwards starts again.
UPDATE folders SET window_days = NULL, window_uid = 0;
