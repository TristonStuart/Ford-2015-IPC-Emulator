use images::as_built;
#[test]
fn import_just_the_ipc_rows() {
    let mut compact = String::new();
    let mut xml = String::from("<AS_BUILT_DATA><DATA LABEL=\"726-01-01\"><CODE>1234</CODE></DATA>");
    for i in 1..=6 {
        for j in 1..=2 {
            let data = if j == 1 {
                vec![1u8, 2, 3, 4, i]
            } else {
                vec![6, 7, j]
            };
            let sum = 39 + i + j + data.iter().sum::<u8>();
            let line = data
                .iter()
                .chain([sum].iter())
                .map(|v| format!("{v:02X}"))
                .collect::<String>();
            compact.push_str(&format!("720G{i}G{j}{line}\r\n"));
            xml.push_str(&format!(
                "<DATA LABEL=\"720-0{i}-0{j}\"><CODE>{line}</CODE><CODE /></DATA>"
            ));
        }
    }
    xml.push_str("</AS_BUILT_DATA>");
    let expected = as_built(&compact).unwrap();
    assert_eq!(expected, as_built(&xml).unwrap());
    assert_eq!(&expected[768..774], &[253, 254, 253, 254, 253, 254]);
    assert!(
        expected[..768]
            .iter()
            .chain(&expected[912..])
            .all(|b| *b == 255)
    );
    assert!(as_built(&compact.replacen("010203", "000203", 1)).is_err());
    assert!(as_built(&format!("{compact}{compact}")).is_err());
    assert!(as_built("720G1G1").is_err());
}
