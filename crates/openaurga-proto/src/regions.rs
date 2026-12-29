//! The countries the AURGA knows, and the 5 GHz channels it offers in each for its own hotspot.

pub struct Region {
    pub code: &'static str,
    pub name: &'static str,
    pub channels: &'static [u32],
}

const S0: &[u32] = &[36, 40, 44, 48, 52, 56, 60, 64, 100, 104, 108, 112, 116, 132, 136, 140];
const S1: &[u32] = &[36, 40, 44, 48, 52, 56, 60, 64, 100, 104, 108, 112, 116, 120, 124, 128, 132, 136, 140, 149, 153, 157, 161, 165];
const S2: &[u32] = &[36, 40, 44, 48, 52, 56, 60, 64, 100, 104, 108, 112, 116, 120, 124, 128, 132, 136, 140];
const S3: &[u32] = &[36, 40, 44, 48, 52, 56, 60, 64, 149, 153, 157, 161, 165];
const S4: &[u32] = &[149, 153, 157, 161];
const S5: &[u32] = &[149, 153, 157, 161, 165];
const S6: &[u32] = &[36, 40, 44, 48, 52, 56, 60, 64];
const S7: &[u32] = &[36, 40, 44, 48];
const S8: &[u32] = &[52, 56, 60, 64, 149, 153, 157, 161, 165];
const S9: &[u32] = &[36, 40, 44, 48, 52, 56, 60, 64, 100, 104, 108, 112, 116, 132, 136, 140, 149, 153, 157, 161, 165];
const S10: &[u32] = &[36, 38, 40, 44, 46, 48, 149, 151, 153, 157, 159, 161, 165];
const S11: &[u32] = &[36, 40, 44, 48, 52, 56, 60, 64, 149, 153, 157, 161];
const S12: &[u32] = &[56, 60, 64, 149, 153, 157, 161, 165];

/// In the order of their names.
#[rustfmt::skip]
pub const REGIONS: &[Region] = &[
    Region { code: "AS", name: "American Samoa", channels: S1 },
    Region { code: "AG", name: "Antigua and Barbuda", channels: S2 },
    Region { code: "AR", name: "Argentina", channels: S8 },
    Region { code: "AW", name: "Aruba", channels: S2 },
    Region { code: "AU", name: "Australia", channels: S3 },
    Region { code: "AT", name: "Austria", channels: S0 },
    Region { code: "AZ", name: "Azerbaijan", channels: S1 },
    Region { code: "BS", name: "Bahamas", channels: S3 },
    Region { code: "BH", name: "Bahrain", channels: S3 },
    Region { code: "BD", name: "Bangladesh", channels: S5 },
    Region { code: "BB", name: "Barbados", channels: S3 },
    Region { code: "BY", name: "Belarus", channels: S2 },
    Region { code: "BE", name: "Belgium", channels: S0 },
    Region { code: "BM", name: "Bermuda", channels: S2 },
    Region { code: "BA", name: "Bosnia and Herzegovina", channels: S2 },
    Region { code: "BR", name: "Brazil", channels: S1 },
    Region { code: "VG", name: "British Virgin Islands", channels: S2 },
    Region { code: "BG", name: "Bulgaria", channels: S0 },
    Region { code: "CA", name: "Canada", channels: S9 },
    Region { code: "KY", name: "Cayman Islands", channels: S1 },
    Region { code: "CL", name: "Chile", channels: S3 },
    Region { code: "CN", name: "China", channels: S10 },
    Region { code: "CO", name: "Colombia", channels: S1 },
    Region { code: "CR", name: "Costa Rica", channels: S1 },
    Region { code: "HR", name: "Croatia", channels: S2 },
    Region { code: "CU", name: "Cuba", channels: S4 },
    Region { code: "CY", name: "Cyprus", channels: S0 },
    Region { code: "CZ", name: "Czech Republic", channels: S0 },
    Region { code: "DK", name: "Denmark", channels: S0 },
    Region { code: "DM", name: "Dominica", channels: S1 },
    Region { code: "DO", name: "Dominican Republic", channels: S1 },
    Region { code: "EC", name: "Ecuador", channels: S1 },
    Region { code: "EG", name: "Egypt", channels: S3 },
    Region { code: "SV", name: "El Salvador", channels: S3 },
    Region { code: "EE", name: "Estonia", channels: S0 },
    Region { code: "FK", name: "Falkland Islands", channels: S1 },
    Region { code: "FI", name: "Finland", channels: S0 },
    Region { code: "FR", name: "France", channels: S0 },
    Region { code: "GF", name: "French Guiana", channels: S2 },
    Region { code: "DE", name: "Germany", channels: S0 },
    Region { code: "GI", name: "Gibraltar", channels: S2 },
    Region { code: "GR", name: "Greece", channels: S0 },
    Region { code: "GP", name: "Guadeloupe", channels: S2 },
    Region { code: "GU", name: "Guam", channels: S1 },
    Region { code: "GT", name: "Guatemala", channels: S3 },
    Region { code: "GG", name: "Guernsey", channels: S2 },
    Region { code: "HT", name: "Haiti", channels: S3 },
    Region { code: "HN", name: "Honduras", channels: S5 },
    Region { code: "HK", name: "Hong Kong", channels: S1 },
    Region { code: "HU", name: "Hungary", channels: S0 },
    Region { code: "IS", name: "Iceland", channels: S0 },
    Region { code: "IN", name: "India", channels: S3 },
    Region { code: "IR", name: "Iran", channels: S4 },
    Region { code: "IE", name: "Ireland", channels: S0 },
    Region { code: "IM", name: "Isle of Man", channels: S2 },
    Region { code: "IL", name: "Israel", channels: S6 },
    Region { code: "IT", name: "Italy", channels: S0 },
    Region { code: "JM", name: "Jamaica", channels: S5 },
    Region { code: "JP", name: "Japan", channels: S2 },
    Region { code: "JE", name: "Jersey", channels: S2 },
    Region { code: "JO", name: "Jordan", channels: S7 },
    Region { code: "KE", name: "Kenya", channels: S7 },
    Region { code: "KI", name: "Kiribati", channels: S1 },
    Region { code: "LA", name: "Laos", channels: S2 },
    Region { code: "LV", name: "Latvia", channels: S0 },
    Region { code: "LB", name: "Lebanon", channels: S1 },
    Region { code: "LS", name: "Lesotho", channels: S2 },
    Region { code: "LI", name: "Liechtenstein", channels: S0 },
    Region { code: "LT", name: "Lithuania", channels: S0 },
    Region { code: "LU", name: "Luxembourg", channels: S0 },
    Region { code: "MO", name: "Macau", channels: S4 },
    Region { code: "MW", name: "Malawi", channels: S1 },
    Region { code: "MY", name: "Malaysia", channels: S3 },
    Region { code: "MV", name: "Maldives", channels: S3 },
    Region { code: "MT", name: "Malta", channels: S0 },
    Region { code: "MQ", name: "Martinique", channels: S2 },
    Region { code: "MR", name: "Mauritania", channels: S2 },
    Region { code: "MU", name: "Mauritius", channels: S2 },
    Region { code: "YT", name: "Mayotte", channels: S2 },
    Region { code: "MX", name: "Mexico", channels: S6 },
    Region { code: "FM", name: "Micronesia", channels: S1 },
    Region { code: "MC", name: "Monaco", channels: S6 },
    Region { code: "MA", name: "Morocco", channels: S7 },
    Region { code: "NL", name: "Netherlands", channels: S0 },
    Region { code: "AN", name: "Netherlands Antilles", channels: S2 },
    Region { code: "NZ", name: "New Zealand", channels: S1 },
    Region { code: "NI", name: "Nicaragua", channels: S1 },
    Region { code: "MK", name: "North Macedonia", channels: S2 },
    Region { code: "MP", name: "Northern Mariana Islands", channels: S1 },
    Region { code: "NO", name: "Norway", channels: S0 },
    Region { code: "OM", name: "Oman", channels: S2 },
    Region { code: "PK", name: "Pakistan", channels: S5 },
    Region { code: "PA", name: "Panama", channels: S3 },
    Region { code: "PG", name: "Papua New Guinea", channels: S3 },
    Region { code: "PE", name: "Peru", channels: S1 },
    Region { code: "PH", name: "Philippines", channels: S1 },
    Region { code: "PL", name: "Poland", channels: S0 },
    Region { code: "PT", name: "Portugal", channels: S0 },
    Region { code: "PR", name: "Puerto Rico", channels: S1 },
    Region { code: "RE", name: "Réunion", channels: S2 },
    Region { code: "RO", name: "Romania", channels: S0 },
    Region { code: "PM", name: "Saint Pierre and Miquelon", channels: S6 },
    Region { code: "SA", name: "Saudi Arabia", channels: S11 },
    Region { code: "SG", name: "Singapore", channels: S3 },
    Region { code: "SK", name: "Slovakia", channels: S0 },
    Region { code: "SI", name: "Slovenia", channels: S0 },
    Region { code: "ZA", name: "South Africa", channels: S2 },
    Region { code: "KR", name: "South Korea", channels: S4 },
    Region { code: "ES", name: "Spain", channels: S0 },
    Region { code: "LK", name: "Sri Lanka", channels: S1 },
    Region { code: "SE", name: "Sweden", channels: S0 },
    Region { code: "CH", name: "Switzerland", channels: S0 },
    Region { code: "SY", name: "Syria", channels: S4 },
    Region { code: "TW", name: "Taiwan", channels: S12 },
    Region { code: "TZ", name: "Tanzania", channels: S4 },
    Region { code: "TH", name: "Thailand", channels: S1 },
    Region { code: "TT", name: "Trinidad and Tobago", channels: S1 },
    Region { code: "TR", name: "Turkey", channels: S0 },
    Region { code: "UM", name: "US Minor Outlying Islands", channels: S1 },
    Region { code: "VI", name: "US Virgin Islands", channels: S1 },
    Region { code: "GB", name: "United Kingdom", channels: S0 },
    Region { code: "US", name: "United States", channels: S1 },
    Region { code: "UY", name: "Uruguay", channels: S1 },
    Region { code: "VE", name: "Venezuela", channels: S3 },
    Region { code: "VN", name: "Vietnam", channels: S3 },
    Region { code: "ZM", name: "Zambia", channels: S2 },
];

/// The countries in the user's language, and in the order of their names there.
pub fn regions() -> Vec<(&'static str, &'static Region)> {
    // Without their accents, which would come after the Z.
    let key = |name: &str| -> String {
        let plain = |c| match c {
            'À'..='Å' => 'A',
            'È'..='Ë' => 'E',
            'Ì'..='Ï' => 'I',
            'Ò'..='Ö' => 'O',
            'Ù'..='Ü' => 'U',
            c => c,
        };
        name.chars().map(plain).collect::<String>().to_lowercase()
    };
    let mut all: Vec<_> = REGIONS.iter().map(|r| (openaurga_text::t(r.name), r)).collect();
    all.sort_by_key(|(name, _)| key(name));
    all
}

pub fn region(code: &str) -> Option<&'static Region> {
    REGIONS.iter().find(|r| r.code.eq_ignore_ascii_case(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_are_found_by_code() {
        assert!(region("gb").is_some_and(|r| r.name == "United Kingdom" && r.channels[0] == 36));
        assert!(region("XX").is_none());
        assert!(REGIONS.iter().all(|r| !r.channels.is_empty() && region(r.code).unwrap().name == r.name));
    }
}
