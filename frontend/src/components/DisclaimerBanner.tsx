export function DisclaimerBanner({ text }: { text?: string }) {
  return (
    <div className="banner banner-info">
      ℹ️ {text ?? "점수는 판정이 아니라 근거 자료입니다. 각 팀원의 활동 근거와 가중치를 함께 확인하세요."}
    </div>
  );
}
