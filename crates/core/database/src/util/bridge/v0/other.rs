use super::*;

impl From<crate::DiscoverBan> for DiscoverBan {
    fn from(value: crate::DiscoverBan) -> Self {
        DiscoverBan {
            id: value.id,
            item_type: value.item_type.into(),
            item_id: value.item_id,
        }
    }
}

impl From<crate::DiscoverRequest> for DiscoverRequest {
    fn from(value: crate::DiscoverRequest) -> Self {
        DiscoverRequest {
            request_type: value.request_type.into(),
            request_id: value.request_id,
            status: value.status.into(),
        }
    }
}

impl From<crate::DiscoverRequestType> for DiscoverRequestType {
    fn from(value: crate::DiscoverRequestType) -> Self {
        match value {
            crate::DiscoverRequestType::Bot => DiscoverRequestType::Bot,
            crate::DiscoverRequestType::Server => DiscoverRequestType::Server,
        }
    }
}

impl From<crate::DiscoverRequestStatus> for DiscoverRequestStatus {
    fn from(value: crate::DiscoverRequestStatus) -> Self {
        match value {
            crate::DiscoverRequestStatus::Removed(s) => DiscoverRequestStatus::Removed(s),
            crate::DiscoverRequestStatus::Approved(s) => DiscoverRequestStatus::Approved(s),
            crate::DiscoverRequestStatus::Denied(s) => DiscoverRequestStatus::Denied(s),
            crate::DiscoverRequestStatus::Pending => DiscoverRequestStatus::Pending,
            crate::DiscoverRequestStatus::UnderReview => DiscoverRequestStatus::UnderReview,
        }
    }
}

impl From<crate::File> for File {
    fn from(value: crate::File) -> Self {
        File {
            id: value.id,
            tag: value.tag,
            filename: value.filename,
            metadata: value.metadata.into(),
            content_type: value.content_type,
            size: value.size,
            deleted: value.deleted,
            reported: value.reported,
            message_id: value.message_id,
            user_id: value.user_id,
            server_id: value.server_id,
            object_id: value.object_id,
        }
    }
}

impl From<File> for crate::File {
    fn from(value: File) -> crate::File {
        crate::File {
            id: value.id,
            tag: value.tag,
            filename: value.filename,
            metadata: value.metadata.into(),
            content_type: value.content_type,
            size: value.size,
            deleted: value.deleted,
            reported: value.reported,
            message_id: value.message_id,
            user_id: value.user_id,
            server_id: value.server_id,
            object_id: value.object_id,
            hash: None,
            uploaded_at: None,
            uploader_id: None,
            used_for: None,
        }
    }
}

impl From<crate::Metadata> for Metadata {
    fn from(value: crate::Metadata) -> Self {
        match value {
            crate::Metadata::File => Metadata::File,
            crate::Metadata::Text => Metadata::Text,
            crate::Metadata::Image {
                width,
                height,
                thumbhash,
                animated,
            } => Metadata::Image {
                width: width as usize,
                height: height as usize,
                thumbhash,
                animated,
            },
            crate::Metadata::Video { width, height } => Metadata::Video {
                width: width as usize,
                height: height as usize,
            },
            crate::Metadata::Audio => Metadata::Audio,
        }
    }
}

impl From<Metadata> for crate::Metadata {
    fn from(value: Metadata) -> crate::Metadata {
        match value {
            Metadata::File => crate::Metadata::File,
            Metadata::Text => crate::Metadata::Text,
            Metadata::Image {
                width,
                height,
                thumbhash,
                animated,
            } => crate::Metadata::Image {
                width: width as isize,
                height: height as isize,
                thumbhash,
                animated,
            },
            Metadata::Video { width, height } => crate::Metadata::Video {
                width: width as isize,
                height: height as isize,
            },
            Metadata::Audio => crate::Metadata::Audio,
        }
    }
}

impl From<crate::PolicyChange> for PolicyChange {
    fn from(value: crate::PolicyChange) -> Self {
        PolicyChange {
            created_time: value.created_time,
            effective_time: value.effective_time,
            description: value.description,
            url: value.url,
        }
    }
}

impl From<crate::Report> for Report {
    fn from(value: crate::Report) -> Self {
        Report {
            id: value.id,
            author_id: value.author_id,
            content: value.content,
            additional_context: value.additional_context,
            status: value.status,
            notes: value.notes,
        }
    }
}
