//! Deterministic metadata for BETA-generated Excel reports.
use anyhow::{Context, Result, ensure};
use std::io::{Cursor, Read, Write};
/// Keep all workbook data, but normalize automatic creation/modification clocks.
/// Report dates in cells are untouched. This accepts BETA-generated workbooks.
pub fn canonical_xlsx(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut source = zip::ZipArchive::new(Cursor::new(bytes))?;
    ensure!(
        source.len() <= 256,
        "Workbook has too many archive entries."
    );
    let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    let mut total = 0u64;
    let mut properties = false;
    for i in 0..source.len() {
        let mut entry = source.by_index(i)?;
        let name = entry.name().to_owned();
        let remaining = 512 * 1024 * 1024 - total;
        ensure!(entry.size() <= remaining, "Workbook exceeds 512 MiB.");
        let mut data = Vec::new();
        entry.by_ref().take(remaining + 1).read_to_end(&mut data)?;
        total += data.len() as u64;
        ensure!(total <= 512 * 1024 * 1024, "Workbook exceeds 512 MiB.");
        if name == "docProps/core.xml" {
            properties = true;
            let mut xml = String::from_utf8(data)?;
            for tag in ["created", "modified"] {
                let start = xml
                    .find(&format!("<dcterms:{tag} "))
                    .context("Workbook date property is missing.")?;
                let content = start
                    + xml[start..]
                        .find('>')
                        .context("Workbook date property is invalid.")?
                    + 1;
                let end = content
                    + xml[content..]
                        .find(&format!("</dcterms:{tag}>"))
                        .context("Workbook date property is not closed.")?;
                xml.replace_range(content..end, "2000-01-01T00:00:00Z");
            }
            data = xml.into_bytes();
        }
        output.start_file(name, options)?;
        output.write_all(&data)?;
    }
    ensure!(properties, "Workbook properties are missing.");
    let mut bytes = output.finish()?.into_inner();
    // ZIP records the host OS in the high byte of "version made by".
    // Use Unix consistently with the explicit 0644 permissions above. Locate
    // headers through the ZIP reader, never by searching compressed payloads.
    let offsets = {
        let mut archive = zip::ZipArchive::new(Cursor::new(&bytes))?;
        (0..archive.len())
            .map(|i| -> Result<usize> {
                Ok(archive.by_index(i)?.central_header_start().try_into()?)
            })
            .collect::<Result<Vec<_>>>()?
    };
    for at in offsets {
        ensure!(
            at + 6 <= bytes.len() && &bytes[at..at + 4] == b"PK\x01\x02",
            "Invalid ZIP central header."
        );
        bytes[at + 5] = 3;
    }
    Ok(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn book(date: &str) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("docProps/core.xml", o).unwrap();
        write!(z,"<dcterms:created type=\"date\">{date}</dcterms:created><dcterms:modified type=\"date\">{date}</dcterms:modified>").unwrap();
        z.start_file("xl/worksheets/sheet1.xml", o).unwrap();
        z.write_all(b"actual report date 2026-10-30").unwrap();
        z.finish().unwrap().into_inner()
    }
    #[test]
    fn clocks_do_not_change_report_bytes() {
        let a = canonical_xlsx(&book("2025-01-01T00:00:00Z")).unwrap();
        let b = canonical_xlsx(&book("2026-10-30T12:00:00Z")).unwrap();
        assert_eq!(a, b);
        let mut z = zip::ZipArchive::new(Cursor::new(a)).unwrap();
        assert_eq!(
            z.by_name("xl/worksheets/sheet1.xml")
                .unwrap()
                .unix_mode()
                .unwrap()
                & 0o777,
            0o644
        );
        let mut s = String::new();
        z.by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        assert_eq!(s, "actual report date 2026-10-30");
        assert!(canonical_xlsx(b"invalid").is_err());
    }
}
