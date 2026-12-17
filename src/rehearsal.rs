// Non-App review control for the thread resolution rehearsal.

pub fn classify(value: u8) -> u8 {
    if value < 12 { value + 1 } else { 0 }
}
