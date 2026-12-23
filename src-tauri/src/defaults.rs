use crate::model::{
    ExamInfoSettings, ExamSettings, HeaderFooterSettings, LayoutSettings, OptionLabelStyle,
    PageSettings, PaperOrientation, PaperSize, QuestionNumberStyle, TypographySettings,
};

pub fn default_exam_settings() -> ExamSettings {
    ExamSettings {
        version: 1,
        page: PageSettings {
            size: PaperSize::A4,
            orientation: PaperOrientation::Portrait,
            margin_top: 20.0,
            margin_right: 18.0,
            margin_bottom: 20.0,
            margin_left: 18.0,
        },
        header_footer: HeaderFooterSettings {
            header_enabled: false,
            header_text: String::new(),
            footer_enabled: true,
            footer_text: String::new(),
            show_page_number: true,
        },
        typography: TypographySettings {
            font_family: "標楷體".into(),
            title_size: 20.0,
            body_size: 12.0,
            option_size: 12.0,
            line_spacing: 1.5,
            paragraph_spacing: 6.0,
            question_spacing: 10.0,
        },
        layout: LayoutSettings {
            question_number_style: QuestionNumberStyle::ArabicDot,
            option_label_style: OptionLabelStyle::Alpha,
            options_per_row: 2,
            show_points: false,
            show_answers: false,
            indent_options: true,
            section_heading: String::new(),
        },
        info: ExamInfoSettings {
            school_name: String::new(),
            subject: String::new(),
            grade: String::new(),
            class_name: String::new(),
            exam_title: "考試試卷".into(),
            exam_date: String::new(),
            instructions: String::new(),
            show_student_name: true,
            show_seat_number: true,
        },
    }
}

pub struct BuiltinTemplate {
    pub name: &'static str,
    pub settings: ExamSettings,
}

pub fn builtin_templates() -> Vec<BuiltinTemplate> {
    let standard = default_exam_settings();

    let mut dense = default_exam_settings();
    dense.typography.body_size = 10.5;
    dense.typography.option_size = 10.5;
    dense.typography.line_spacing = 1.25;
    dense.typography.paragraph_spacing = 3.0;
    dense.typography.question_spacing = 6.0;
    dense.layout.options_per_row = 1;
    dense.page.margin_top = 15.0;
    dense.page.margin_bottom = 15.0;
    dense.page.margin_left = 15.0;
    dense.page.margin_right = 15.0;

    let mut roomy = default_exam_settings();
    roomy.typography.body_size = 13.0;
    roomy.typography.option_size = 13.0;
    roomy.typography.line_spacing = 2.0;
    roomy.typography.paragraph_spacing = 12.0;
    roomy.typography.question_spacing = 18.0;
    roomy.layout.options_per_row = 2;

    vec![
        BuiltinTemplate {
            name: "標準考卷",
            settings: standard,
        },
        BuiltinTemplate {
            name: "密集排版",
            settings: dense,
        },
        BuiltinTemplate {
            name: "寬鬆排版",
            settings: roomy,
        },
    ]
}
