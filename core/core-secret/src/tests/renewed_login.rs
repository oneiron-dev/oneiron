//! The rule of a login that renews itself (the mail design's gap mail-4): its kept value goes to its issuer, in
//! the body of one request, and into no request of a caller; the short-lived value it buys is what is placed, and
//! an answer is stripped of both.
