//! The Owner's archive carries an uploaded file, and a restore on a new machine holds it again, bound to the rows
//! that used it: the pack's read of a version asks the Store for the bytes of that row.
