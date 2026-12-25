//! The Excel 2010 settings of data bars (`x14:dataBar`): kept on save, each with its own rule.

use turaexcel_core::RangeRef;
use turaexcel_model::{BarAxis, BarBound, BarDirection, CfRule, CfValueKind, Color, DataBarExt, Workbook};

use super::minimal;
use crate::{read_xlsx, write_xlsx};

/// Three bars in an order that is neither the extension's nor their priorities': one with Excel's
/// own defaults, one with every setting, and one with no extension.
const BARS: &str = r#"<sheetData/>
<conditionalFormatting sqref="B2:B9"><cfRule type="dataBar" priority="3"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar><extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{AAAAAAAA-0000-0000-0000-000000000001}</x14:id></ext></extLst></cfRule></conditionalFormatting>
<conditionalFormatting sqref="C2:C9"><cfRule type="dataBar" priority="1"><dataBar showValue="0"><cfvo type="num" val="-5"/><cfvo type="formula" val="$E$1"/><color rgb="FFFF0000"/></dataBar><extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{AAAAAAAA-0000-0000-0000-000000000002}</x14:id></ext></extLst></cfRule></conditionalFormatting>
<conditionalFormatting sqref="D2:D9"><cfRule type="dataBar" priority="2"><dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF00B050"/></dataBar></cfRule></conditionalFormatting>
<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings>
<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="dataBar" id="{AAAAAAAA-0000-0000-0000-000000000002}"><x14:dataBar minLength="5" maxLength="80" showValue="0" border="1" gradient="0" direction="rightToLeft" negativeBarBorderColorSameAsPositive="0" axisPosition="middle"><x14:cfvo type="num"><xm:f>-5</xm:f></x14:cfvo><x14:cfvo type="formula"><xm:f>$E$2</xm:f></x14:cfvo><x14:borderColor rgb="FF112233"/><x14:negativeFillColor theme="5" tint="0.4"/><x14:negativeBorderColor rgb="FF445566"/><x14:axisColor rgb="FF778899"/></x14:dataBar></x14:cfRule><xm:sqref>C2:C9</xm:sqref></x14:conditionalFormatting>
<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="dataBar" id="{AAAAAAAA-0000-0000-0000-000000000001}"><x14:dataBar minLength="0" maxLength="100" border="1" negativeBarBorderColorSameAsPositive="0"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:borderColor rgb="FF638EC6"/><x14:negativeFillColor rgb="FFFF0000"/><x14:negativeBorderColor rgb="FFFF0000"/><x14:axisColor rgb="FF000000"/></x14:dataBar></x14:cfRule><xm:sqref>B2:B9</xm:sqref></x14:conditionalFormatting>
</x14:conditionalFormattings></ext></extLst>"#;

/// The settings of the bar over `range`, and whether it is a gradient.
fn bar(wb: &Workbook, range: &str) -> (bool, Option<DataBarExt>) {
    let range = RangeRef::parse(range).unwrap();
    let cf = wb.sheets[0].cond_formats.iter().find(|cf| cf.ranges == [range]).unwrap();
    let CfRule::DataBar { gradient, ext, .. } = &cf.rule else { panic!("{cf:?}") };
    (*gradient, ext.as_deref().cloned())
}

#[test]
fn data_bar_settings_survive_a_save_with_their_own_rule() {
    let defaults = DataBarExt {
        min: BarBound::Auto,
        max: BarBound::Auto,
        min_length: 0,
        max_length: 100,
        border: true,
        negative_border_same: false,
        border_color: Some(Color::Rgb(0x638EC6)),
        negative_fill_color: Some(Color::Rgb(0xFF0000)),
        negative_border_color: Some(Color::Rgb(0xFF0000)),
        axis_color: Some(Color::Rgb(0)),
        ..DataBarExt::default()
    };
    let every = DataBarExt {
        min: BarBound::Same,
        max: BarBound::Own(CfValueKind::Formula("$E$2".into())),
        min_length: 5,
        max_length: 80,
        border: true,
        direction: BarDirection::RightToLeft,
        negative_fill_same: false,
        negative_border_same: false,
        axis: BarAxis::Middle,
        fill_color: None,
        border_color: Some(Color::Rgb(0x112233)),
        negative_fill_color: Some(Color::Theme(5, 400)),
        negative_border_color: Some(Color::Rgb(0x445566)),
        axis_color: Some(Color::Rgb(0x778899)),
    };
    let check = |wb: &Workbook| {
        assert_eq!(bar(wb, "B2:B9"), (true, Some(defaults.clone())));
        assert_eq!(bar(wb, "C2:C9"), (false, Some(every.clone())));
        assert_eq!(bar(wb, "D2:D9"), (true, None));
    };
    let (wb, report) = read_xlsx(&minimal(BARS, &[], "", "")).unwrap();
    check(&wb);
    // What the grid doesn't draw is said once, when the file opens.
    assert_eq!(report.warnings.iter().filter(|w| w.contains("\"dataBar\"")).count(), 1, "{:?}", report.warnings);
    let (again, _) = read_xlsx(&write_xlsx(&wb).unwrap()).unwrap();
    check(&again);
    assert_eq!(again.sheets[0].cond_formats, wb.sheets[0].cond_formats);
}

/// Lengths a file gives outside 0 to 100, or crossed, are saved in range: Excel repairs the others.
#[test]
fn data_bar_lengths_are_kept_in_range() {
    let odd = BARS
        .replace(r#"minLength="5" maxLength="80""#, r#"minLength="95" maxLength="4000000""#)
        .replace(r#"minLength="0" maxLength="100""#, r#"minLength="70" maxLength="30""#);
    let (wb, _) = read_xlsx(&minimal(&odd, &[], "", "")).unwrap();
    for wb in [&wb, &read_xlsx(&write_xlsx(&wb).unwrap()).unwrap().0] {
        for range in ["B2:B9", "C2:C9"] {
            let ext = bar(wb, range).1.unwrap();
            assert!(ext.min_length <= ext.max_length && ext.max_length <= 100, "{ext:?}");
        }
    }
}
