use duplicate::duplicate_item;
use sqlx::{postgres::PgTypeInfo, Postgres};

use crate::qp::{DuplicateClassification, Exam, Semester};

impl sqlx::Type<Postgres> for Exam {
    fn type_info() -> <Postgres as sqlx::Database>::TypeInfo {
        <String as sqlx::Type<Postgres>>::type_info()
    }
}

impl sqlx::Type<Postgres> for Semester {
    fn type_info() -> <Postgres as sqlx::Database>::TypeInfo {
        PgTypeInfo::with_name("VARCHAR")
    }
}

impl sqlx::Type<Postgres> for DuplicateClassification {
    fn type_info() -> <Postgres as sqlx::Database>::TypeInfo {
        <String as sqlx::Type<Postgres>>::type_info()
    }
}

#[duplicate_item(
    DBEncodeDecode;
    [ Exam ];
    [ Semester ];
)]
impl sqlx::Decode<'_, sqlx::Postgres> for DBEncodeDecode {
    fn decode(
        value: <sqlx::Postgres as sqlx::Database>::ValueRef<'_>,
    ) -> Result<Self, sqlx::error::BoxDynError> {
        Ok(Self::try_from(value.as_str()?)?)
    }
}

impl sqlx::Decode<'_, sqlx::Postgres> for DuplicateClassification {
    fn decode(
        value: <sqlx::Postgres as sqlx::Database>::ValueRef<'_>,
    ) -> Result<Self, sqlx::error::BoxDynError> {
        let s = value.as_str()?;
        match s {
            "CONFIRMED_FILE_DUPLICATE" => Ok(DuplicateClassification::ConfirmedFileDuplicate),
            "POSSIBLE_ACADEMIC_DUPLICATE" => Ok(DuplicateClassification::PossibleAcademicDuplicate),
            "DISTINCT_VARIANT" => Ok(DuplicateClassification::DistinctVariant),
            "METADATA_CONFLICT" => Ok(DuplicateClassification::MetadataConflict),
            _ => Ok(DuplicateClassification::None),
        }
    }
}

impl<'q> sqlx::Encode<'q, Postgres> for Exam {
    fn encode_by_ref(
        &self,
        buf: &mut <Postgres as sqlx::Database>::ArgumentBuffer<'q>,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        <String as sqlx::Encode<'q, Postgres>>::encode_by_ref(&String::from(self), buf)
    }
}

impl<'q> sqlx::Encode<'q, Postgres> for Semester {
    fn encode_by_ref(
        &self,
        buf: &mut <Postgres as sqlx::Database>::ArgumentBuffer<'q>,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        <String as sqlx::Encode<'q, Postgres>>::encode_by_ref(&String::from(self), buf)
    }
}

impl<'q> sqlx::Encode<'q, Postgres> for DuplicateClassification {
    fn encode_by_ref(
        &self,
        buf: &mut <Postgres as sqlx::Database>::ArgumentBuffer<'q>,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        let s = match self {
            DuplicateClassification::ConfirmedFileDuplicate => "CONFIRMED_FILE_DUPLICATE",
            DuplicateClassification::PossibleAcademicDuplicate => "POSSIBLE_ACADEMIC_DUPLICATE",
            DuplicateClassification::DistinctVariant => "DISTINCT_VARIANT",
            DuplicateClassification::MetadataConflict => "METADATA_CONFLICT",
            DuplicateClassification::None => "NONE",
        };
        <String as sqlx::Encode<'q, Postgres>>::encode_by_ref(&s.to_string(), buf)
    }
}

